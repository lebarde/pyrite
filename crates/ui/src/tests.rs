//! The window's tests: egui_kittest drives the real `App` (clicks, keys, the accessibility
//! tree) and checks the session.

use super::*;
use egui::{Key, Modifiers};
use pyrite_engine::Session;
use serde_json::json;

use crate::keys::shortcut_name;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pyrite_engine::sample::sample_document;

pub(crate) fn harness(s: Session) -> Harness<'static, App> {
    Harness::builder().with_size(egui::vec2(900.0, 600.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s),
    )
}

#[test]
fn shortcut_names_match_the_registry() {
    assert_eq!(shortcut_name(egui::Key::B, true, false, false), "Mod+B");
    assert_eq!(shortcut_name(egui::Key::S, true, true, false), "Mod+Shift+S");
    assert_eq!(shortcut_name(egui::Key::ArrowUp, false, false, false), "Up");
    assert_eq!(shortcut_name(egui::Key::Comma, true, false, false), "Mod+,");
    assert_eq!(shortcut_name(egui::Key::Backtick, true, true, false), "Mod+Shift+`");
    assert_eq!(shortcut_name(egui::Key::Quote, true, true, false), "Mod+Shift+'");
    // egui's symbol for Minus is the typographic `−`: the registry's is the key's `-`.
    assert_eq!(shortcut_name(egui::Key::Minus, true, false, false), "Mod+-");
    assert_eq!(shortcut_name(egui::Key::Minus, false, false, false), "-");
    let s = Session::new(sample_document());
    assert_eq!(s.by_shortcut(&shortcut_name(egui::Key::Z, true, false, false)).map(|c| c.id), Some("edit.undo"));
}

/// Every node the UI asks the theme for is in the style tree's vocabulary: the editor in
/// each view, the panels, the palette.
#[test]
fn the_ui_only_paints_nodes_of_the_vocabulary() {
    let dir = temp_root().join(format!("pyrite-ui-vocab-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("folder")).unwrap();
    let note =
        "---\ntags: [a]\ndue: 2026-11-05\n---\n# Title\n[[Other]] #tag\n- [x] done\n| a | b |\n|---|---|\n| 1 | 2 |";
    std::fs::write(dir.join("Note.md"), note).unwrap();
    std::fs::write(dir.join("Other.md"), "back to [[Note]]").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": dir.join("Note.md").to_str().unwrap()})).unwrap();
    s.run("workspace.showProperties", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    for mode in ["source", "reading", "livePreview"] {
        h.state_mut().session.run("workspace.setViewMode", &json!({"mode": mode})).unwrap();
        h.run();
    }
    h.state_mut().session.run("select.all", &json!({})).unwrap();
    h.state_mut().session.run("workspace.newTab", &json!({})).unwrap();
    h.run();
    h.state_mut().session.run("workspace.prevTab", &json!({})).unwrap();
    h.state_mut().palette = Some(Palette::default());
    h.run();
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The toolbar runs commands: click Bold through the accessibility tree, check the session.
#[test]
fn clicking_bold_runs_format_bold() {
    let mut s = Session::new(sample_document());
    s.run("select.text", &json!({"text": "command"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_all_by_label("Bold").last().expect("the menu row").click();
    h.run();
    // Inline formatting is Markdown text: the markers are in the block's text.
    assert!(h.state().session.tab.doc.block(1).is_some_and(|b| b.text.contains("**command**")));
    assert!(h.state().session.can_undo());
}

pub(crate) fn click(h: &mut Harness<'static, App>, p: egui::Pos2) {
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

/// Live Preview: a click on a checkbox toggles that item, the caret stays where it was.
#[test]
fn clicking_a_checkbox_toggles_the_task() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("intro\n- [ ] buy milk").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let p = h.state().editor.checkbox_center(1).expect("the box is drawn");
    click(&mut h, p);
    assert_eq!(h.state().session.tab.doc.plain_text(), "intro\n- [x] buy milk");
    assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(0, 0));
}

/// A click on a rendered link follows it (here a web link: the window is asked to open it).
#[test]
fn clicking_a_rendered_link_follows_it() {
    let mut s =
        Session::new(pyrite_engine::model::Document::from_text("intro\nsee [site](https://example.org) now").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let at = pyrite_engine::model::Pos::new(1, 7);
    let p = h.state().editor.point_of(&h.state().session.tab.doc, at).expect("the link is shown");
    click(&mut h, p + egui::vec2(4.0, 0.0));
    let opened = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::OpenUrl(u) if u.url == "https://example.org"));
    assert!(opened, "{:?}", h.output().platform_output.commands);
    // Following a link doesn't move the caret.
    assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(0, 0));
}

/// Unchanged blocks are not laid out again: a frame with nothing new lays out nothing.
#[test]
fn unchanged_lines_come_from_the_layout_cache() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.step();
    assert_eq!(h.state().editor.laid_out, 0);
    // The caret moves: the line it leaves and the line it reaches change view.
    h.state_mut().session.run("caret.docEnd", &json!({})).unwrap();
    h.step();
    assert_eq!(h.state().editor.laid_out, 2);
    // Typing: the edited line only.
    h.state_mut().session.run("text.insert", &json!({"text": "!"})).unwrap();
    h.step();
    assert_eq!(h.state().editor.laid_out, 1);
}

/// The system's temp folder as the app shows and stores paths: its links followed (on macOS
/// `/var` is `/private/var`, which is what the app's canonical paths carry), and without the
/// `\\?\` that `std::fs::canonicalize` puts on Windows.
pub(crate) fn temp_root() -> std::path::PathBuf {
    let tmp = std::env::temp_dir();
    let Ok(real) = std::fs::canonicalize(&tmp) else { return tmp };
    match real.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => std::path::PathBuf::from(plain),
        None => real,
    }
}

/// A vault on disk for the shell tests: `A.md`, and `sub/B.md` linking to it.
fn vault(name: &str) -> (std::path::PathBuf, Session) {
    let dir = temp_root().join(format!("pyrite-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("A.md"), "# A\nalpha\n").unwrap();
    std::fs::write(dir.join("sub/B.md"), "see [[A]]\n").unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

/// The graph view: the toolbar opens it, it unfolds and settles, typing doesn't reach the
/// hidden note, a click on a dot opens that note and the graph steps aside.
#[test]
fn the_graph_view_shows_the_vault_and_opens_a_note() {
    let (dir, s) = vault("graph");
    let mut h = harness(s);
    h.run();
    h.get_by_label("Open Graph").click();
    h.run_steps(3);
    assert!(h.state().session.tab.graph_view.is_some());
    assert_eq!(h.state().graph.data().nodes.len(), 2);
    assert_eq!(h.state().graph.data().links, vec![(0, 1)]);
    h.run_steps(400);
    assert!(!h.state().graph.moving(), "the layout settles");
    h.event(egui::Event::Text("x".into()));
    h.run_steps(2);
    assert!(!h.state().session.tab.dirty, "typing doesn't edit the hidden note");
    let p = h.state().graph.screen_pos("A.md").expect("A is drawn");
    click(&mut h, p);
    h.run_steps(2);
    assert!(h.state().session.tab.graph_view.is_none(), "the graph steps aside");
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")));
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug: a drag that starts on a dot moves that dot, not the whole graph. egui calls it a
/// drag only once the pointer has moved a few points, often off the dot by then: what counts is
/// where the button went down.
#[test]
fn a_drag_from_a_dot_moves_that_dot() {
    let (dir, s) = vault("graphdrag");
    let mut h = harness(s);
    h.run();
    h.state_mut().session.run("graph.openGlobal", &json!({})).unwrap();
    h.run_steps(400);
    let a = h.state().graph.screen_pos("A.md").expect("A is drawn");
    let b = h.state().graph.screen_pos("sub/B.md").expect("B is drawn");
    // Away from B: the drag stretches the link, where a pan would keep the dots as they were.
    let away = (a - b).normalized();
    h.hover_at(a);
    h.run_steps(2); // the layout moves: it never stops repainting
    h.event(egui::Event::PointerButton {
        pos: a,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
    // A quick hand: the first frame of the drag already finds the pointer well off the dot.
    let mut p = a;
    for step in [20.0, 10.0, 10.0, 10.0] {
        p += away * step;
        h.event(egui::Event::PointerMoved(p));
        h.run_steps(2);
    }
    let a2 = h.state().graph.screen_pos("A.md").expect("A is drawn");
    let b2 = h.state().graph.screen_pos("sub/B.md").expect("B is drawn");
    assert!(a2.distance(p) < 8.0, "A follows the pointer: {a2:?} for {p:?}");
    // A pan moves both dots alike (the gap between them changed by 0.1 point before the fix);
    // B follows A only by its link.
    assert!(((a2 - b2) - (a - b)).length() > 8.0, "A moved apart from B: {a:?} {b:?} -> {a2:?} {b2:?}");
    h.event(egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mod+= and Mod+- zoom the whole window, Mod+0 puts it back; over the graph, they zoom the graph
/// instead. Keep the Window on Top asks the window to.
#[test]
fn the_window_zooms_and_stays_on_top() {
    let (dir, mut s) = vault("winzoom");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Equals);
    h.run();
    assert_eq!(h.state().session.appearance.zoom, 1.1);
    assert!((h.ctx.zoom_factor() - 1.1).abs() < 0.001, "{}", h.ctx.zoom_factor());
    // `+` with Mod, Shift or not (an AZERTY keyboard's, the keypad's), zooms in too.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Plus);
    h.run();
    assert_eq!(h.state().session.appearance.zoom, 1.25);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Plus);
    h.run();
    assert!(h.state().session.appearance.zoom > 1.25, "{}", h.state().session.appearance.zoom);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Minus);
    h.run();
    assert_eq!(h.state().session.appearance.zoom, 0.9);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    h.run();
    assert!((h.ctx.zoom_factor() - 1.0).abs() < 0.001);
    // Over the graph, the graph zooms and the window stays.
    h.state_mut().session.run("graph.openGlobal", &json!({})).unwrap();
    h.run_steps(5);
    let before = h.state().graph.zoom();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Equals);
    h.run_steps(30);
    assert_eq!(h.state().session.appearance.zoom, 1.0);
    assert!(h.state().graph.zoom() > before * 1.2, "the graph zoomed");
    h.state_mut().session.run("window.toggleAlwaysOnTop", &json!({})).unwrap();
    h.run_steps(1);
    let asked = h
        .output()
        .viewport_output
        .values()
        .any(|v| v.commands.contains(&egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop)));
    assert!(asked || h.state().on_top, "the window is asked to stay on top");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug: the graph button opens the open note's local graph; Mod+click opens the whole
/// vault's in a new tab; zoom keys zoom; a right click on a dot opens its menu (its name,
/// then its commands with their icons), whose Copy path puts the path on the clipboard.
#[test]
fn the_graph_button_menu_and_zoom() {
    let (dir, mut s) = vault("graphmenu");
    s.run("file.open", &json!({"path": "sub/B.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_label("Open Graph").click();
    h.run_steps(3);
    assert!(h.state().session.tab.graph_view.as_ref().is_some_and(|g| g.local));
    // Mod+click: the whole vault, in a new tab.
    h.get_by_label("Close Graph View").click_modifiers(Modifiers::COMMAND);
    h.run_steps(3);
    assert_eq!(h.state().session.tab_count(), 2);
    assert!(h.state().session.tab.graph_view.as_ref().is_some_and(|g| !g.local));
    h.run_steps(400);
    // `+` zooms in, eased.
    let before = h.state().graph.zoom();
    h.key_press(Key::Plus);
    h.run_steps(30);
    let after = h.state().graph.zoom();
    assert!((after / before - pyrite_engine::cmd::graph::ZOOM_STEP).abs() < 0.01, "{before} {after}");
    // Right click on A: its menu.
    let p = h.state().graph.screen_pos("A.md").expect("A is drawn");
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
    // The note's name heads the menu (the explorer shows it too).
    assert_eq!(h.get_all_by_label("A").count(), 2);
    for label in ["Open in new tab", "Rename…", "Move file to…", "Copy path", "Delete file"] {
        h.get_by_label(label);
    }
    h.get_by_label("Copy path").hover();
    h.run();
    h.get_by_label("From vault folder").click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "A.md"));
    assert!(copied, "{:?}", h.output().platform_output.commands);
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The time-lapse: the button starts it, Space pauses and resumes it, it ends by itself.
#[test]
fn the_time_lapse_plays_pauses_and_ends() {
    let (dir, s) = vault("film");
    let mut h = harness(s);
    h.run();
    h.get_by_label("Open Graph").click();
    h.run_steps(3);
    h.get_by_label("Play Time-lapse").click();
    h.run_steps(10);
    let progress = |h: &Harness<'static, App>| h.state().graph.film.as_ref().map(|f| f.progress());
    let p = progress(&h).expect("the film plays");
    assert!(p > 0.0 && p < 1.0, "{p}");
    h.key_press(Key::Space);
    h.run_steps(10);
    let paused = progress(&h);
    h.run_steps(10);
    assert_eq!(progress(&h), paused, "paused");
    h.get_by_label("Time-lapse position");
    h.key_press(Key::Space);
    h.run_steps(1200);
    assert!(h.state().graph.film.is_none(), "the film ends by itself");
    assert!(h.state().session.tab.graph_view.is_some(), "the graph stays");
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// bugs: moving on in the graph cycle stops the time-lapse of the view being left.
#[test]
fn the_graph_cycle_stops_the_time_lapse() {
    let (dir, s) = vault("film-cycle");
    let mut h = harness(s);
    h.run();
    h.get_by_label("Open Graph").click();
    h.run_steps(3);
    h.get_by_label("Play Time-lapse").click();
    h.run_steps(10);
    assert!(h.state().graph.film.is_some(), "the film plays");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::G);
    h.run_steps(3);
    assert!(h.state().graph.film.is_none(), "the film stops");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug: without a vault the graph view shows what it will be, and offers to open one.
#[test]
fn the_graph_view_without_a_vault_explains_itself() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.get_by_label("Open Graph").click();
    h.run();
    // The explorer offers it too: the graph's button is the last one.
    let buttons: Vec<_> = h.get_all_by_label("Open a vault…").collect();
    assert_eq!(buttons.len(), 2);
    buttons.last().unwrap().click();
    h.run();
    assert!(h.state().picker.is_some(), "the vault picker opens");
}

/// Owner's bug: F11 asks the window for full screen, the panels staying; Mod+F11, Shift+F11 or both
/// go to Focus Mode: only the note shows, its other paragraphs dimmed when asked; Escape leaves
/// it.
#[test]
fn focus_mode_shows_only_the_note() {
    let (dir, mut s) = vault("focusmode");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("focus.setDimParagraphs", &json!({"value": true})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_label("New Note");
    h.key_press(Key::F11);
    h.run();
    assert!(h.state().session.workspace.fullscreen && !h.state().session.focus_mode(), "F11 alone");
    h.get_by_label("New Note");
    h.key_press(Key::F11);
    h.run();
    for mods in [Modifiers::SHIFT, Modifiers::COMMAND | Modifiers::SHIFT] {
        h.key_press_modifiers(mods, Key::F11);
        h.run();
        assert!(h.state().session.focus_mode(), "{mods:?}");
        h.key_press(Key::Escape);
        h.run();
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::F11);
    h.run();
    assert!(h.state().session.focus_mode());
    let asked =
        h.output().viewport_output.values().any(|v| v.commands.contains(&egui::ViewportCommand::Fullscreen(true)));
    assert!(asked || h.state().fullscreen, "the window is asked for full screen");
    assert!(h.query_by_label("New Note").is_none(), "no toolbar");
    assert!(h.query_by_label("Backlinks").is_none(), "no panels");
    assert!(h.state().editor.dim);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().session.workspace.fullscreen);
    h.get_by_label("New Note");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Over the graph too, F11 is full screen and Shift+F11 Focus Mode.
#[test]
fn the_graph_keeps_the_full_screen_keys() {
    let (dir, mut s) = vault("graph-f11");
    s.run("graph.openGlobal", &json!({})).unwrap();
    let mut h = harness(s);
    h.run_steps(2);
    h.key_press(Key::F11);
    h.run_steps(2);
    assert!(h.state().session.workspace.fullscreen && !h.state().session.focus_mode());
    h.key_press_modifiers(Modifiers::SHIFT, Key::F11);
    h.run_steps(2);
    assert!(h.state().session.focus_mode());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The side panels' views: search (a click on a line opens the note on the hit), tags (a
/// click searches for the tag), outline (a click goes to the heading), properties (edit,
/// add).
#[test]
fn search_tags_outline_and_properties_panels() {
    let (dir, mut s) = vault("panels");
    std::fs::write(dir.join("Plan.md"), "---\nstatus: draft\n---\n# Goals\nship the #release soon\n## Risks\nnone")
        .unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    h.run();
    assert_eq!(h.state().session.workspace.left_view, pyrite_engine::LeftView::Search);
    h.get_by_role(egui::accesskit::Role::TextInput).click();
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("ship");
    h.run();
    assert_eq!(h.state().search.results().len(), 1);
    h.get_by_label("ship the #release soon").click();
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Plan.md")));
    assert_eq!(h.state().session.selected_text(), "ship");
    // Tags: a click searches for the tag.
    h.get_by_label("Show Tags").click();
    h.run();
    h.get_by_label("#release").click();
    h.run();
    assert_eq!(h.state().session.search_query, "tag:#release");
    assert_eq!(h.state().session.workspace.left_view, pyrite_engine::LeftView::Search);
    // Outline: a click goes to the heading.
    h.get_by_label("Show Outline").click();
    h.run();
    h.get_by_label("Risks").click();
    h.run();
    assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(2, 0));
    // Properties: edit a value.
    h.get_by_label("Show File Properties").click();
    h.run();
    let field =
        h.get_all_by_role(egui::accesskit::Role::TextInput).find(|n| n.value().as_deref() == Some("draft")).unwrap();
    field.click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_all_by_role(egui::accesskit::Role::TextInput)
        .find(|n| n.value().as_deref() == Some("draft"))
        .unwrap()
        .type_text("done");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.tab.doc.property("status").as_deref(), Some("done"));
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Embeds: a picture shows (at its `|width`), a note's section shows in a frame, a missing
/// name says so; a line of only embeds shows them in its place until the caret comes.
#[test]
fn pictures_and_notes_are_embedded() {
    let (dir, mut s) = vault("embeds");
    let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
    img.save(dir.join("red.png")).unwrap();
    std::fs::write(dir.join("Part.md"), "# One\nfirst\n# Two\nsecond").unwrap();
    std::fs::write(dir.join("Host.md"), "top\n![[red.png]]\n![[red.png|20]] and text\n![[Part#Two]]\n![[nowhere.png]]")
        .unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Host.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let e = |h: &Harness<'static, App>, b: usize| h.state().editor.embeds_of(b);
    assert_eq!(e(&h, 1), (vec![("image", egui::vec2(40.0, 20.0))], true));
    let (third, hidden) = e(&h, 2);
    assert_eq!(third, vec![("image", egui::vec2(20.0, 10.0))]);
    assert!(!hidden, "text beside an embed stays");
    assert_eq!(e(&h, 3).0.first().map(|x| x.0), Some("note"));
    assert_eq!(e(&h, 4).0.first().map(|x| x.0), Some("missing"));
    // The caret on the line: its source shows, the picture under it.
    h.state_mut().run("select.set", json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 0}}));
    h.run();
    assert!(!e(&h, 1).1);
    // Source mode shows no embeds.
    h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
    h.run();
    assert!(e(&h, 2).0.is_empty());
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mermaid (#18): a fence shows its diagram in place of its code while the caret is
/// outside it (always in Reading view, never in Source mode); one that can't be drawn
/// shows why; the theme knows every node painted.
#[test]
fn mermaid_fences_show_their_diagram() {
    let text =
        "top\n```mermaid\ngraph LR\nA-->|go|B((B))\nsubgraph s\nB\nend\n```\n```mermaid\ngraph LR\nA[oops\n```\nend";
    let mut s = Session::new(pyrite_engine::model::Document::from_text(text).unwrap());
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    let blocks = |h: &Harness<'static, App>| -> Vec<usize> { h.state().editor.lines.iter().map(|l| l.block).collect() };
    let e = |h: &Harness<'static, App>, b: usize| h.state().editor.embeds_of(b);
    let (shown, hidden) = e(&h, 1);
    assert_eq!(shown.first().map(|x| x.0), Some("diagram"));
    assert!(hidden, "the diagram stands for the fence's code");
    assert!(shown[0].1.y > 40.0, "{shown:?}");
    assert!(!blocks(&h).contains(&3), "the fence's other lines are hidden: {:?}", blocks(&h));
    assert_eq!(e(&h, 8).0.first().map(|x| x.0), Some("diagram-error"));
    // The caret in the fence: its source, the diagram under its last line.
    h.state_mut().run("select.set", json!({"anchor": {"block": 3, "off": 1}, "focus": {"block": 3, "off": 1}}));
    h.run();
    assert!(e(&h, 1).0.is_empty());
    assert!(blocks(&h).contains(&3));
    let (under, hidden) = e(&h, 7);
    assert_eq!(under.first().map(|x| x.0), Some("diagram"), "previewed while it is edited");
    assert!(!hidden, "the source stays");
    // A typed mistake shows at once, under the source too.
    h.state_mut().run("select.set", json!({"anchor": {"block": 9, "off": 0}, "focus": {"block": 9, "off": 0}}));
    h.run();
    assert_eq!(e(&h, 11).0.first().map(|x| x.0), Some("diagram-error"));
    h.state_mut().run("select.set", json!({"anchor": {"block": 10, "off": 6}, "focus": {"block": 10, "off": 6}}));
    h.state_mut().run("text.insert", json!({"text": "]"}));
    h.run();
    assert_eq!(e(&h, 11).0.first().map(|x| x.0), Some("diagram"), "and follows the typing: {:?}", blocks(&h));
    assert!(e(&h, 7).0.is_empty() && !e(&h, 1).0.is_empty(), "the other fence is rendered again");
    // Reading view: always the diagram; Source mode: never.
    h.state_mut().run("workspace.setViewMode", json!({"mode": "reading"}));
    h.run();
    assert_eq!(e(&h, 1).0.first().map(|x| x.0), Some("diagram"));
    h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
    h.run();
    assert!(e(&h, 1).0.is_empty());
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
}

/// Embedded searches (#6): a `query` fence lists the notes it finds in place of its text,
/// leaves out its own note, shows why a query can't run, follows the vault, and opens a note.
#[test]
fn a_query_block_lists_the_notes_it_finds() {
    let (dir, mut s) = vault("query");
    std::fs::write(dir.join("Q.md"), "top\n```query\nalpha\n```\n```query\n/(/\n```\nend\n").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "Q.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    let e = |h: &Harness<'static, App>, b: usize| h.state().editor.embeds_of(b);
    assert_eq!(e(&h, 1).0.first().map(|x| x.0), Some("query"));
    assert!(e(&h, 1).1, "in place of the fence's text");
    assert_eq!(e(&h, 4).0.first().map(|x| x.0), Some("query-error"));
    let short = e(&h, 1).0[0].1.y;
    // A new note it finds shows.
    std::fs::write(dir.join("New.md"), "alpha again\n").unwrap();
    h.state_mut().run("vault.refresh", json!({}));
    h.run();
    assert!(e(&h, 1).0[0].1.y > short, "one row more");
    // In Source mode, its text; while edited, its text with the list under it.
    h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
    h.run();
    assert!(e(&h, 1).0.is_empty());
    h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
    h.state_mut().run("select.set", json!({"anchor": {"block": 2, "off": 0}, "focus": {"block": 2, "off": 0}}));
    h.run();
    assert_eq!(e(&h, 3).0.first().map(|x| x.0), Some("query"));
    assert!(!e(&h, 3).1);
    // A click on a note opens it.
    h.state_mut().run("select.set", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}}));
    h.run();
    let at = h.state().editor.embed_rect(1).unwrap();
    let row = at.left_top() + egui::vec2(12.0, 44.0);
    click(&mut h, row);
    h.run();
    let open = h.state().session.tab.path.clone().unwrap();
    assert!(!open.ends_with("Q.md"), "{open:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Replace across the vault (#6): from the search pane, after saying how much it changes.
#[test]
fn a_search_is_replaced_across_the_vault_after_asking() {
    let (dir, mut s) = vault("replace");
    std::fs::write(dir.join("sub/C.md"), "alpha alpha\n").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("workspace.showSearch", &json!({"query": "alpha"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_label("Replace in Vault").click();
    h.run();
    use egui_kittest::kittest::NodeT;
    let with = |n: &egui_kittest::Node<'_>| n.accesskit_node().placeholder() == Some("Replace with");
    h.get_all_by_role(egui::accesskit::Role::TextInput).find(with).unwrap().focus();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).find(with).unwrap().type_text("beta");
    h.run();
    h.get_by_label("Replace all").click();
    h.run();
    assert!(h.state().confirm_replace.is_some(), "it asks first");
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "# A\nalpha\n");
    let replace = h.get_all_by_label("Replace all").last().unwrap();
    replace.click();
    h.run();
    assert!(h.state().confirm_replace.is_none());
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "# A\nbeta\n");
    assert_eq!(std::fs::read_to_string(dir.join("sub/C.md")).unwrap(), "beta beta\n");
    assert_eq!(h.state().session.status, "Replaced. Matches: 3, notes: 2");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The search pane's options (#29): the query explained, the lines collapsed, the results
/// copied; with nothing typed, the recent searches, one click away.
#[test]
fn the_search_pane_explains_collapses_copies_and_remembers() {
    let (dir, mut s) = vault("search-options");
    s.run("workspace.showSearch", &json!({"query": "alpha"})).unwrap();
    let mut h = harness(s);
    h.run();
    assert!(h.query_by_label("Match text \"alpha\"").is_none());
    h.get_by_label("Explain Search Term").click();
    h.run();
    h.run();
    assert!(h.state().session.options.search.explain);
    h.get_by_label("Match text \"alpha\"");
    // Its lines show, then only the notes.
    assert!(h.query_by_label("alpha").is_some());
    h.get_by_label("Collapse Results").click();
    h.run();
    h.run();
    assert!(h.state().session.options.search.collapsed);
    assert!(h.query_by_label("alpha").is_none(), "no line left");
    h.get_by_label("Copy Search Results").click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "- [[A]]\n"));
    assert!(copied, "{:?}", h.output().platform_output.commands);
    // A result opened: the query is a recent search; with the field emptied, it is offered.
    h.state_mut().session.run("search.recent", &json!({"add": "alpha"})).unwrap();
    h.state_mut().session.run("workspace.showSearch", &json!({"query": ""})).unwrap();
    h.run();
    h.run();
    h.get_by_label("Recent Searches");
    h.get_by_label("alpha").click();
    h.run();
    h.run();
    assert_eq!(h.state().session.search_query, "alpha");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The explorer's sort orders (#5): from its button; folders stay first; the choice is the
/// vault's.
#[test]
fn the_explorer_sorts_its_files() {
    use std::time::{Duration, SystemTime};
    let (dir, s) = vault("sort");
    std::fs::write(dir.join("zebra.md"), "z").unwrap();
    let old = SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options().write(true).open(dir.join("zebra.md")).unwrap().set_modified(old).unwrap();
    let mut s = s;
    s.run("vault.refresh", &json!({})).unwrap();
    let names = |s: &mut Session| -> Vec<String> {
        let t = s.run("vault.tree", &json!({})).unwrap();
        t["tree"]["children"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(names(&mut s), ["sub", "A.md", "zebra.md"], "case doesn't count");
    let mut h = harness(s);
    h.run();
    h.get_by_label("Sort Files").click();
    h.run();
    h.get_by_label("Name (Z to A)").click();
    h.run();
    assert_eq!(names(&mut h.state_mut().session), ["sub", "zebra.md", "A.md"]);
    let born = |name: &str| std::fs::metadata(dir.join(name)).and_then(|m| m.created()).ok();
    // (Not every file system dates a file's creation: some answer with its last change.)
    let dated = born("zebra.md") >= born("A.md");
    let created = dated.then_some(("createdNew", ["sub", "zebra.md", "A.md"]));
    let orders = [("modifiedOld", ["sub", "zebra.md", "A.md"]), ("modifiedNew", ["sub", "A.md", "zebra.md"])];
    for (order, want) in orders.into_iter().chain(created) {
        h.state_mut().run("files.setSort", json!({"order": order}));
        assert_eq!(names(&mut h.state_mut().session), want, "{order}");
    }
    let options = std::fs::read_to_string(dir.join(".pyrite/options.json")).unwrap();
    assert!(options.contains(if dated { "createdNew" } else { "modifiedNew" }), "{options}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A diagram starts from an example of its type (owner's request, 2026-11-05): the button
/// of the formatting bar lists the types; the caret ends up in the source, the diagram under.
#[test]
fn a_diagram_is_inserted_from_the_formatting_bar() {
    let mut h = harness(Session::new(pyrite_engine::model::Document::from_text("text").unwrap()));
    h.run();
    h.get_by_label("Insert Diagram").click();
    h.run();
    h.get_by_label("Pie chart").click();
    h.run();
    let text = h.state().session.tab.doc.plain_text();
    assert!(text.starts_with("text\n```mermaid\npie title"), "{text}");
    let last = h.state().session.tab.doc.blocks.len() - 1;
    let shown = h.state().editor.embeds_of(last).0;
    assert_eq!(shown.first().map(|x| x.0), Some("diagram"), "{text}");
}

/// Math (#18): inline math and a `$$` block are painted as formulas (the block's other
/// lines hidden) until the caret enters them; the theme knows every node.
#[test]
fn math_is_painted_until_edited() {
    let (dir, mut s) = vault("math");
    std::fs::write(dir.join("M.md"), "intro\nArea $\\pi r^2$ and $\\foo$.\n$$\n\\frac{a}{b}\n$$\nend").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "M.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let placed = |h: &Harness<'static, App>| -> Vec<(usize, usize)> {
        h.state().editor.lines.iter().map(|l| (l.block, l.formulas())).collect()
    };
    let lines = placed(&h);
    assert!(lines.contains(&(1, 2)), "{lines:?}");
    assert!(lines.contains(&(2, 1)), "{lines:?}");
    assert!(!lines.iter().any(|(b, _)| *b == 3 || *b == 4), "the block's other lines: {lines:?}");
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    // The caret in the block shows its source.
    h.state_mut().run("select.set", json!({"anchor": {"block": 3, "off": 0}, "focus": {"block": 3, "off": 0}}));
    h.run();
    let lines = placed(&h);
    assert!(lines.contains(&(2, 0)) && lines.contains(&(3, 0)) && lines.contains(&(4, 0)), "{lines:?}");
    assert!(lines.contains(&(1, 2)), "{lines:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Reading view shows a code block's code without its ``` fences; Live Preview too, while
/// the caret is outside the block (owner's review, 2026-11-04), with room above and below the
/// code and its language at its top right; with its fences once the caret enters.
#[test]
fn reading_view_hides_code_fences() {
    let (dir, mut s) = vault("fences");
    std::fs::write(dir.join("F.md"), "a\n```rust\nfn x() {}\n```\n~~~\n```\n~~~\nb").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "F.md"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let blocks: Vec<usize> = h.state().editor.lines.iter().map(|l| l.block).collect();
    assert_eq!(blocks, vec![0, 2, 5, 7], "a ``` inside a ~~~ block is code");
    h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
    h.run();
    let blocks = |h: &Harness<'static, App>| h.state().editor.lines.iter().map(|l| l.block).collect::<Vec<_>>();
    assert_eq!(blocks(&h), vec![0, 2, 5, 7], "the caret is on the first line");
    // The code has room above and below it, and names its language at its top right.
    let style = |h: &Harness<'static, App>, b: usize| {
        h.state().editor.lines.iter().find(|l| l.block == b).map(|l| l.style().padding).unwrap()
    };
    assert!(style(&h, 2).top > 0.0 && style(&h, 2).bottom > 0.0, "{:?}", style(&h, 2));
    assert_eq!(h.state().editor.code_label_of(2).as_deref(), Some("rust"));
    assert_eq!(h.state().editor.code_label_of(5), None, "a fence without a language");
    h.state_mut().run("select.set", json!({"anchor": {"block": 2, "off": 0}, "focus": {"block": 2, "off": 0}}));
    h.run();
    assert_eq!(blocks(&h), vec![0, 1, 2, 3, 5, 7], "the caret's block shows its fences");
    assert_eq!(h.state().editor.code_label_of(2), None, "the fence names it");
    assert_eq!(style(&h, 2).top, 0.0);
    h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
    h.run();
    assert_eq!(h.state().editor.lines.len(), 8);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Callouts (#18): the title line shows its title in the type's colour, the body its
/// text; a folded callout shows only its title until the caret enters it; the theme knows
/// every node.
#[test]
fn callouts_show_their_title_and_fold() {
    let (dir, mut s) = vault("callouts");
    std::fs::write(dir.join("C.md"), "intro\n> [!tip] Remember\n> the **body**\n\n> [!faq]-\n> hidden answer\nend")
        .unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let shown = |h: &Harness<'static, App>| -> Vec<(usize, String)> {
        h.state().editor.lines.iter().map(|l| (l.block, l.shown_text().to_string())).collect()
    };
    let lines = shown(&h);
    let (slot, after) = (pyrite_engine::render::ICON_SLOT, pyrite_engine::render::ICON_SLOT_AFTER);
    assert!(lines.contains(&(1, format!("{slot}Remember"))), "{lines:?}");
    assert!(lines.contains(&(2, "the body".into())), "{lines:?}");
    assert!(lines.contains(&(4, format!("{slot}Faq{after}"))), "{lines:?}");
    // Each title shows its type's icon; a foldable one its chevron (folded: right).
    let names = |h: &Harness<'static, App>, b| -> Vec<&str> {
        h.state().editor.icons_of(b).into_iter().map(|(n, _)| n).collect()
    };
    assert_eq!(names(&h, 1), vec!["callout-tip"]);
    assert_eq!(names(&h, 4), vec!["callout-question", "chevron-right"]);
    assert!(!lines.iter().any(|(b, _)| *b == 5), "folded: {lines:?}");
    let tip = h.state().editor.lines.iter().find(|l| l.block == 1).map(|l| l.style().color);
    let body = h.state().editor.lines.iter().find(|l| l.block == 0).map(|l| l.style().color);
    assert_ne!(tip, body, "the title takes the type's colour");
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    // A click on the chevron unfolds it in the view; the note's text doesn't change.
    let text = h.state().session.tab.doc.plain_text();
    let chevron = h.state().editor.icons_of(4).get(1).map(|(_, p)| *p).unwrap();
    click(&mut h, chevron);
    h.run();
    assert!(shown(&h).iter().any(|(b, t)| *b == 5 && t.contains("hidden answer")), "{:?}", shown(&h));
    assert_eq!(names(&h, 4), vec!["callout-question", "chevron-down"]);
    assert_eq!(h.state().session.tab.doc.plain_text(), text);
    assert!(!h.state().session.tab.dirty);
    // Reading view: a click anywhere on the title folds it again.
    h.state_mut().run("workspace.setViewMode", json!({"mode": "reading"}));
    h.run();
    let title = h.state().editor.lines.iter().find(|l| l.block == 4).map(|l| l.screen_rect().center()).unwrap();
    click(&mut h, title);
    h.run();
    assert!(!shown(&h).iter().any(|(b, _)| *b == 5), "{:?}", shown(&h));
    h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
    h.run();
    // In Live Preview too (as Obsidian, observed): it unfolds, and folds again.
    let title = h.state().editor.lines.iter().find(|l| l.block == 4).map(|l| l.screen_rect().center()).unwrap();
    for open in [true, false] {
        click(&mut h, title);
        h.run();
        assert_eq!(shown(&h).iter().any(|(b, _)| *b == 5), open, "{:?}", shown(&h));
    }
    // The caret in the folded callout opens it.
    h.state_mut().run("select.set", json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}}));
    h.run();
    assert!(shown(&h).iter().any(|(b, t)| *b == 5 && t.contains("hidden answer")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Footnotes in Reading view (#18): numbered by first reference, their definitions gathered
/// at the end under a rule, each with a way back; a click on a number goes to its note and
/// back. Live Preview keeps labels and places.
#[test]
fn reading_view_gathers_footnotes() {
    let (dir, mut s) = vault("footnotes");
    std::fs::write(dir.join("F.md"), "[^b]: Bee.\nOne[^a] two[^b].\n[^a]: Ay.\n[^z]: Unused.\nend").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "F.md"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let shown = |h: &Harness<'static, App>| -> Vec<(usize, String)> {
        h.state().editor.lines.iter().map(|l| (l.block, l.shown_text().to_string())).collect()
    };
    let after = pyrite_engine::render::ICON_SLOT_AFTER;
    assert_eq!(
        shown(&h),
        vec![
            (1, "One1 two2.".into()),
            (4, "end".into()),
            (2, format!("1. Ay.{after}")),
            (0, format!("2. Bee.{after}")),
        ]
    );
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    // The way back goes to the reference's line.
    let back = h.state().editor.icons_of(0).first().map(|(n, p)| (*n, *p)).unwrap();
    assert_eq!(back.0, "footnote-back");
    click(&mut h, back.1);
    assert_eq!(h.state().editor.jumped_to(), Some(1));
    // Live Preview: labels, in place.
    h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
    h.run();
    assert_eq!(shown(&h).iter().map(|(b, _)| *b).collect::<Vec<_>>(), vec![0, 1, 2, 3, 4]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Panes: every pane is painted with its own tab bar; a click in a pane without the focus
/// gives it the focus (three panes here: A | B over C).
#[test]
fn split_panes_show_their_notes() {
    let (dir, mut s) = vault("split");
    std::fs::write(dir.join("C.md"), "# C\ngamma").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("workspace.splitVertical", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "sub/B.md"})).unwrap();
    s.run("workspace.splitHorizontal", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    // A (left) and B (top right) are painted from their parked tabs, C in the editor.
    assert_eq!(h.state().pane_editors.len(), 2, "two panes without the focus");
    assert!(h.state().pane_editors.values().all(|e| !e.lines.is_empty()), "both painted");
    assert!(!h.state().editor.lines.is_empty());
    // One tab bar per pane: each pane's tab is a button.
    for name in ["A", "B", "C"] {
        let by = egui_kittest::kittest::by().label(name).role(egui::accesskit::Role::Button);
        assert!(h.query_all(by).next().is_some(), "{name}'s tab");
    }
    let first = h.state().session.panes().panes().first().map(|p| p.id).unwrap();
    let at = h.state().pane_editors.get(&first).and_then(|e| e.lines.first()).map(|l| l.rect().center()).unwrap();
    click(&mut h, at);
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")), "A's pane is active");
    assert_eq!(h.state().pane_editors.len(), 2);
    // Resized: the left pane takes three quarters, B's tab (right) moves right.
    let width = |h: &Harness<'static, App>| {
        let by = egui_kittest::kittest::by().label("B").role(egui::accesskit::Role::Button);
        // B's tab, not the format bar's Bold button.
        h.query_all(by).map(|n| n.rect()).filter(|r| r.top() < 100.0).map(|r| r.left()).fold(f32::MIN, f32::max)
    };
    let before = width(&h);
    h.state_mut().run("workspace.resizeSplit", json!({"split": [], "sizes": [3, 1]}));
    h.run();
    assert!(width(&h) > before + 50.0, "{before} → {}", width(&h));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Right-click menu on selected text »: a right click on the
/// selection opens the editor's menu (links, Format, Paragraph, Insert, clipboard) and its
/// rows run on the selection; a right click elsewhere moves the caret first.
#[test]
fn a_right_click_in_the_note_opens_the_editor_menu() {
    let (dir, mut s) = vault("editor-menu");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("select.text", &json!({"text": "alpha"})).unwrap();
    let mut h = harness(s);
    h.run();
    let secondary = |h: &mut Harness<'static, App>, p: egui::Pos2| {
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
    };
    let line = h.state().editor.lines.iter().find(|l| l.block == 1).map(|l| l.screen_rect()).expect("alpha");
    secondary(&mut h, egui::pos2(line.left() + 12.0, line.center().y));
    assert!(!h.state().session.tab.sel.is_collapsed(), "the selection stays");
    for label in ["Add link", "Add external link", "Format", "Paragraph", "Insert", "Cut", "Copy", "Paste"] {
        h.get_by_label(label);
    }
    h.get_by_label("Format").hover();
    h.run();
    h.get_all_by_label("Bold").last().expect("the menu row").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\n**alpha**");
    // Outside the selection: the caret moves there, nothing is selected.
    let heading = h.state().editor.lines.iter().find(|l| l.block == 0).map(|l| l.screen_rect()).expect("A");
    secondary(&mut h, egui::pos2(heading.right() - 4.0, heading.center().y));
    assert!(h.state().session.tab.sel.is_collapsed());
    assert!(h.query_by_label("Add link").is_none());
    h.get_by_label("Format");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Closing and reopening the window: the active tab and each note's caret come back
/// (owner's request, 2026-10-21).
#[test]
fn the_active_tab_and_carets_come_back_after_closing() {
    let (dir, mut s) = vault("reopen");
    s.remember_workspace();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "sub/B.md", "newTab": true})).unwrap();
    let mut h = harness(s);
    h.run();
    // Back to A from the tab bar, caret on "alpha"'s end.
    h.state_mut().tab_ask(tabs::TabAsk::Activate(0));
    h.run();
    h.state_mut().run("caret.docEnd", json!({}));
    h.run();
    h.state_mut().save_on_exit();
    drop(h);
    let mut t = Session::new(pyrite_engine::model::Document::new());
    t.remember_workspace();
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let mut h = harness(t);
    h.run();
    let s = &h.state().session;
    assert_eq!(s.tabs().len(), 2);
    assert_eq!(s.active_tab(), 0, "{:?}", s.tabs());
    assert_eq!(s.tab.doc.plain_text(), "# A\nalpha");
    assert_eq!(s.tab.sel, pyrite_engine::Selection::caret(s.tab.doc.end()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Leaving the app saves the open note at once, without a frame: Android suspends the window
/// and runs none (the phone's bug, 2026-12-15: text typed, then Home within 2 s, was lost).
#[test]
fn leaving_saves_the_typed_note_without_a_frame() {
    let (dir, mut s) = vault("leave");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().session.run("caret.docEnd", &json!({})).unwrap();
    h.state_mut().session.run("text.insert", &json!({"text": " beta"})).unwrap();
    // No frame runs here: the save on leaving must not wait for one.
    h.state_mut().save_on_exit();
    let on_disk = std::fs::read_to_string(dir.join("A.md")).unwrap();
    assert!(on_disk.contains("alpha beta"), "{on_disk:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The words before the caret, as the soft keyboard is told them: the last 64 characters, never
/// a cut inside a character, nothing for an offset that is not in the text.
#[test]
fn the_text_before_the_caret_is_its_last_characters() {
    assert_eq!(text_before_caret("Note de test, lien vers", 14), "Note de test, ");
    assert_eq!(text_before_caret("héllo wörld", "héllo".len()), "héllo");
    assert_eq!(text_before_caret("héllo", 2), "", "inside the é: not a boundary");
    assert_eq!(text_before_caret("abc", 9), "", "past the end");
    let long = "x".repeat(100);
    assert_eq!(text_before_caret(&long, 100).len(), CARET_CONTEXT_CHARS);
}

/// The soft keyboard capitalizes from the words before the caret, which Android can't see on
/// its own after a touch: the note's text before the caret is handed to it each frame (the
/// phone's bug, 2026-12-16: after « lien » the first letter typed came out a capital).
#[test]
fn the_keyboard_is_told_the_words_before_the_caret() {
    let (dir, mut s) = vault("caret-context");
    std::fs::write(dir.join("Lien.md"), "Note de test Alpha, lien vers Alpha.\n").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "Lien.md"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(412.0, 915.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.state_mut().run("select.set", json!({"anchor": {"block": 0, "off": 25}, "focus": {"block": 0, "off": 25}}));
    h.run();
    assert_eq!(take_caret_context(&h.ctx).as_deref(), Some("Note de test Alpha, lien "));
    h.state_mut().run("select.set", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}}));
    h.run();
    assert_eq!(take_caret_context(&h.ctx).as_deref(), Some(""), "at the start of the note");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The phone's keyboard keeps its copy of the text while it writes a word and deletes it with
/// ⌫: what it sent shows in the words before the caret in the very frame it arrives, so it isn't
/// restarted between its keys; the caret moved by something else (a tap, a command) restarts it,
/// its copy taken again from the note (owner's bug, 2026-12-18: ⌫ misbehaved after a word was
/// typed, the keyboard's copy disagreeing with the words it was told).
#[test]
fn the_keyboard_keeps_its_copy_while_it_writes_and_restarts_when_the_caret_moves() {
    use crate::keys::from_keyboard;
    let (dir, mut s) = vault("keyboard-copy");
    std::fs::write(dir.join("Mots.md"), "Une ligne\n").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "Mots.md"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(412.0, 915.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.state_mut().run("select.set", json!({"anchor": {"block": 0, "off": 9}, "focus": {"block": 0, "off": 9}}));
    h.run();
    let mut was = take_caret_context(&h.ctx);
    assert_eq!(was.as_deref(), Some("Une ligne"));
    // A space and a word as Gboard composes it, then ⌫ shortening it, then ⌫ removing the space.
    let steps = [
        (("", ""), " ", "Une ligne "),
        (("", ""), "m", "Une ligne m"),
        (("m", ""), "mo", "Une ligne mo"),
        (("mo", ""), "mot", "Une ligne mot"),
        (("mot", ""), "mo", "Une ligne mo"),
        (("mo", ""), "m", "Une ligne m"),
        (("m", ""), "", "Une ligne "),
        ((" ", ""), "", "Une ligne"),
    ];
    for ((before, after), text, expected) in steps {
        h.input_mut().events.extend(from_keyboard(before, after, text));
        h.step();
        let now = take_caret_context(&h.ctx);
        assert_eq!(now.as_deref(), Some(expected), "after {before:?} → {text:?}");
        assert!(!soft_keyboard_restart(was.as_deref(), now.as_deref(), true, false), "{expected:?}");
        was = now;
    }
    // Nothing happened: nothing to restart.
    h.step();
    let now = take_caret_context(&h.ctx);
    assert!(!soft_keyboard_restart(was.as_deref(), now.as_deref(), false, false));
    // The caret moved without the keyboard: its copy is stale.
    h.state_mut().run("select.set", json!({"anchor": {"block": 0, "off": 3}, "focus": {"block": 0, "off": 3}}));
    h.step();
    let now = take_caret_context(&h.ctx);
    assert_eq!(now.as_deref(), Some("Une"));
    assert!(soft_keyboard_restart(was.as_deref(), now.as_deref(), false, false));
    // A touch restarts it, whatever the words.
    assert!(soft_keyboard_restart(now.as_deref(), now.as_deref(), false, true));
    let _ = std::fs::remove_dir_all(&dir);
}

/// File recovery: Open Local History lists the note's snapshots and puts one back.
#[test]
fn local_history_restores_a_snapshot() {
    let (dir, mut s) = vault("history");
    s.snapshots = Some(dir.join(".cache-recovery"));
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " beta"})).unwrap();
    s.run("file.save", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("recovery.list", json!({}));
    h.run();
    // The note before Pyrite saved it (the save itself is within the 5-minute interval, and
    // is the file on disk anyway).
    let n = h.state().history.as_ref().map(|w| w.snapshots.len());
    assert_eq!(n, Some(1));
    let oldest = h.state().history.as_ref().and_then(|w| w.snapshots.last().map(|s| s.0));
    h.state_mut().history.as_mut().unwrap().selected = oldest;
    h.run();
    h.get_by_label("Restore this version").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
    assert!(h.state().history.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Rename »: renaming shows the current name (greyed) and the new name selected
/// whole, so typing replaces it; no JSON. F2 asks the same about the open note.
#[test]
fn rename_asks_for_a_name_not_json() {
    let (dir, mut s) = vault("rename-dialog");
    s.run("file.open", &json!({"path": "sub/B.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press(Key::F2);
    h.run();
    h.run();
    assert!(h.state().palette.is_none(), "no JSON form");
    let r = h.state().rename.as_ref().expect("the dialog");
    assert_eq!((r.from.as_str(), r.name.as_str()), ("sub/B.md", "B"));
    // The new name is selected: typing replaces it.
    h.event(egui::Event::Text("Bee".into()));
    h.run();
    assert_eq!(h.state().rename.as_ref().map(|r| r.new_name.as_str()), Some("Bee"));
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().rename.is_none());
    assert!(dir.join("sub/Bee.md").exists() && !dir.join("sub/B.md").exists());
    // From the explorer's menu, about another note.
    h.state_mut().panel_ask(Ask::Rename("A.md".into()));
    h.run();
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().rename.is_none() && dir.join("A.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Rename »: the note's name shows on top as an H1 title, without `.md`; editing
/// it renames the file (Escape gives up); the setting hides it.
#[test]
fn the_inline_title_renames_the_note() {
    let (dir, mut s) = vault("inline-title");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let rect = h.state().editor.title_rect.expect("a title on top");
    click(&mut h, rect.center());
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("Alpha".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(dir.join("Alpha.md").exists() && !dir.join("A.md").exists());
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha", "the text is untouched");
    assert!(!h.state().session.tab.dirty);
    h.state_mut().run("appearance.toggleInlineTitle", json!({"value": false}));
    h.state_mut().editor.title_rect = None;
    h.run();
    assert!(h.state().editor.title_rect.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « File name: a slash must not be typed in » — a `/` (or `:`…) typed
/// in the title never entered it; before, the rename failed on Enter and the title went
/// back to the old name, losing what was typed.
#[test]
fn the_inline_title_refuses_a_slash() {
    let (dir, mut s) = vault("title-slash");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let rect = h.state().editor.title_rect.expect("a title on top");
    click(&mut h, rect.center());
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("Plan/B".into()));
    h.run();
    h.event(egui::Event::Text(": v2".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(dir.join("PlanB v2.md").exists(), "renamed without the refused characters");
    assert!(!dir.join("A.md").exists() && !dir.join("Plan").exists());
    if cfg!(windows) {
        // (Windows has no such names.)
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    // A name made elsewhere with a `:` stays as it is when the title is only visited.
    std::fs::write(dir.join("Q: old.md"), "text").unwrap();
    h.state_mut().run("vault.refresh", json!({}));
    h.state_mut().run("file.open", json!({"path": "Q: old.md"}));
    h.run();
    let rect = h.state().editor.title_rect.expect("a title on top");
    click(&mut h, rect.center());
    h.run();
    click(&mut h, rect.center() + egui::vec2(0.0, 120.0));
    h.run();
    h.run();
    assert!(dir.join("Q: old.md").exists(), "not renamed");
    let _ = std::fs::remove_dir_all(&dir);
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

/// Settings › Canvas › Default wheel behavior (#35, M18): the wheel zooms, or moves the board,
/// as chosen.
#[test]
fn the_canvas_wheel_zooms_or_pans_as_chosen() {
    let (dir, mut s) = vault("canvas-wheel");
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    let a = s.run("canvas.addCard", &json!({"text": "A", "x": 0, "y": 0})).unwrap()["id"].as_str().unwrap().to_string();
    let mut h = harness(s);
    h.run();
    h.run();
    let wheel = |h: &mut Harness<'static, App>| {
        let at = h.state().board.screen_rect(&h.state().session, &a).unwrap().center() + egui::vec2(0.0, 150.0);
        h.hover_at(at);
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -120.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        for _ in 0..30 {
            h.run();
        }
    };
    let size = |h: &Harness<'static, App>| h.state().board.screen_rect(&h.state().session, &a).unwrap().size();
    let before = size(&h);
    wheel(&mut h);
    assert!(size(&h).x < before.x - 1.0, "zoomed out: {before:?} → {:?}", size(&h));
    h.state_mut().session.run("canvas.setOptions", &json!({"wheel": "pan"})).unwrap();
    let (zoomed, center) = (size(&h), h.state().board.view_center());
    wheel(&mut h);
    assert!((size(&h).x - zoomed.x).abs() < 0.5, "the same zoom");
    assert_ne!(h.state().board.view_center(), center, "the board moved");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Canvas: cards are moved by dragging, joined by dragging from a side dot, written in after
/// a double-click on the board; Delete removes the selected card; Mod+Z undoes.
#[test]
fn the_canvas_board_moves_connects_and_writes() {
    let (dir, mut s) = vault("board");
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    let a = s.run("canvas.addCard", &json!({"text": "A", "x": 0, "y": 0})).unwrap()["id"].as_str().unwrap().to_string();
    let b =
        s.run("canvas.addCard", &json!({"text": "B", "x": 400, "y": 0})).unwrap()["id"].as_str().unwrap().to_string();
    let mut h = harness(s);
    h.run();
    h.run();
    let card = |h: &Harness<'static, App>, id: &str| {
        h.state().session.tab.canvas.as_ref().unwrap().canvas.card(id).cloned().unwrap()
    };
    // Move A down by dragging its middle.
    let ra = h.state().board.screen_rect(&h.state().session, &a).unwrap();
    drag(&mut h, ra.center(), ra.center() + egui::vec2(0.0, 40.0));
    assert!(card(&h, &a).y > 10, "A moved: {}", card(&h, &a).y);
    // Join A to B from A's right dot.
    let ra = h.state().board.screen_rect(&h.state().session, &a).unwrap();
    let rb = h.state().board.screen_rect(&h.state().session, &b).unwrap();
    h.hover_at(ra.center());
    h.run();
    drag(&mut h, ra.right_center(), rb.center());
    let edges = h.state().session.tab.canvas.as_ref().unwrap().canvas.edges.clone();
    assert_eq!(edges.len(), 1, "an arrow");
    assert_eq!((edges[0].from_node.as_str(), edges[0].to_node.as_str()), (a.as_str(), b.as_str()));
    // Delete B (its arrow goes), then undo.
    let rb = h.state().board.screen_rect(&h.state().session, &b).unwrap();
    click(&mut h, rb.center());
    h.run();
    h.key_press(Key::Delete);
    h.run();
    assert!(h.state().session.tab.canvas.as_ref().unwrap().canvas.card(&b).is_none());
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(h.state().session.tab.canvas.as_ref().unwrap().canvas.card(&b).is_some());
    // The board's Add card button makes a card and writes in it.
    h.get_by_label("Add card (double-click the board)").click();
    h.run();
    h.run();
    assert_eq!(h.state().session.tab.canvas.as_ref().unwrap().canvas.nodes.len(), 3);
    assert!(h.state().board.is_editing());
    h.event(egui::Event::Text("Hello".into()));
    h.run();
    // The board's empty top left (right of the ribbon and the file explorer).
    click(&mut h, egui::pos2(300.0, 120.0));
    h.run();
    let texts: Vec<String> =
        h.state().session.tab.canvas.as_ref().unwrap().canvas.nodes.iter().filter_map(|n| n.text.clone()).collect();
    assert!(texts.contains(&"Hello".to_string()), "{texts:?}");
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The file explorer lists the vault; a click opens the note; its backlinks show.
#[test]
fn the_explorer_opens_notes_and_the_backlinks_follow() {
    let (dir, s) = vault("explorer");
    let mut h = harness(s);
    h.run();
    h.get_by_label("A").click();
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")));
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
    // The backlinks panel names B (in the explorer too: two "B" rows).
    assert_eq!(h.get_all_by_label("B").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

fn tab_titles(h: &Harness<'static, App>) -> Vec<String> {
    h.state().session.tabs().into_iter().map(|t| t.title).collect()
}

/// Tabs from the window: a middle click in the explorer opens a new tab, `+` an empty one
/// (which shows what to do and takes no typing), Mod+1 and Ctrl+Tab switch, Mod+W closes,
/// a tab's close button too.
#[test]
fn tabs_open_switch_and_close_from_the_window() {
    let (dir, mut s) = vault("tabs");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    // The explorer's row comes first (the backlinks panel names B too).
    let p = h.get_all_by_label("B").next().unwrap().rect().center();
    h.hover_at(p);
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run();
    assert_eq!(tab_titles(&h), ["A", "B"]);
    h.get_by_label("New tab").click();
    h.run();
    assert_eq!(tab_titles(&h), ["A", "B", "New tab"]);
    h.get_by_label("No file is open");
    // Its shortcuts are the commands' own, named as the status bar names them.
    let keys: Vec<String> =
        crate::panes::empty_tab_actions(&h.state().session, false).into_iter().map(|(_, key, _)| key).collect();
    // (Open terminal has no shortcut.)
    let shown =
        ["Mod+N", "Mod+O", "", "Mod+W"].map(|k| if k.is_empty() { String::new() } else { crate::bars::key_label(k) });
    assert_eq!(keys, shown);
    assert!(!keys[0].contains("Mod"), "{keys:?}");
    h.event(egui::Event::Text("typed".into()));
    h.run();
    assert!(h.state().session.tab_is_empty());
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num1);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
    h.key_press_modifiers(Modifiers::CTRL, Key::Tab);
    h.run();
    assert_eq!(h.state().session.active_tab(), 1);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run();
    assert_eq!(tab_titles(&h), ["A", "New tab"]);
    // The active tab's close button.
    h.get_by_label("Close New tab").click();
    h.run();
    assert_eq!(tab_titles(&h), ["A"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The toolbar: notes, history, the palette, the settings, the view; no theme button. The
/// formatting bar holds the Markdown buttons; Settings › Editor hides it.
#[test]
fn the_formatting_bar_is_hidden_from_the_settings() {
    let mut s = Session::new(sample_document());
    s.run("select.text", &json!({"text": "command"})).unwrap();
    let mut h = harness(s);
    h.run();
    for label in ["New Note", "Undo", "Redo", "Open Command Palette", "Open Settings", "Toggle Reading View"] {
        h.get_by_label(label);
    }
    assert!(h.query_by_label("Toggle Light/Dark Mode").is_none());
    for label in ["Italic", "Heading", "Quote", "Bulleted List", "To-do List", "Code Block", "Insert Wikilink"] {
        h.get_by_label(label);
    }
    h.get_by_label("Italic").click();
    h.run();
    assert!(h.state().session.tab.doc.block(1).is_some_and(|b| b.text.contains("*command*")));
    // Reading view has no use for it: it goes, and comes back with editing (owner's review,
    // 2026-11-04: it showed greyed out).
    h.state_mut().run("workspace.setViewMode", json!({"mode": "reading"}));
    h.run();
    assert!(h.query_by_label("Italic").is_none());
    h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
    h.run();
    h.get_by_label("Italic");
    // Mod+, opens the settings (a command); the Editor section's choice hides the bar.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run();
    assert!(h.state().settings.is_some());
    h.get_by_label("Editor").click();
    h.run();
    h.get_by_value("Above the note").click();
    h.run();
    h.get_by_label("Hidden").click();
    h.run();
    assert!(!h.state().session.appearance.format_bar);
    assert!(h.query_by_label("Italic").is_none());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().settings.is_none());
}

/// Owner's bug (2026-11-04): the settings window is larger than it was (620 points), and it
/// moves by its title and resizes by its corner.
#[test]
fn the_settings_window_is_large_movable_and_resizable() {
    fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, by: egui::Vec2) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.event(egui::Event::PointerMoved(from));
        h.run();
        h.event(button(from, true));
        h.run();
        for i in 1..=4 {
            h.event(egui::Event::PointerMoved(from + by * (i as f32 / 4.0)));
            h.run();
        }
        h.event(button(from + by, false));
        h.run();
    }
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run();
    let id = egui::Id::new(crate::settings::WINDOW_ID);
    let rect = |h: &Harness<'static, App>| h.ctx.memory(|m| m.area_rect(id)).expect("the settings window");
    let first = rect(&h);
    assert!(first.width() > 800.0, "{first:?}");
    assert!(first.max.x <= 900.0 && first.max.y <= 600.0, "{first:?}");
    // Its title bar moves it.
    drag(&mut h, first.left_top() + egui::vec2(200.0, 12.0), egui::vec2(-10.0, -40.0));
    let moved = rect(&h);
    assert!((moved.min.y - first.min.y + 40.0).abs() < 4.0, "{first:?} → {moved:?}");
    assert!((moved.min.x - first.min.x + 10.0).abs() < 4.0, "{first:?} → {moved:?}");
    assert!((moved.width() - first.width()).abs() < 2.0, "{moved:?}");
    // Its bottom-right corner resizes it.
    drag(&mut h, moved.right_bottom() - egui::vec2(2.0, 2.0), egui::vec2(-150.0, -100.0));
    let smaller = rect(&h);
    assert!(smaller.width() < moved.width() - 100.0, "{moved:?} → {smaller:?}");
    assert!(smaller.height() < moved.height() - 60.0, "{moved:?} → {smaller:?}");
    assert!(h.state().settings.is_some());
}

/// Typing `[[` lists the notes; typing narrows them, Down and Enter write the link;
/// Escape closes the list and Enter is a line break again.
#[test]
fn typing_a_link_offers_the_notes() {
    let (dir, mut s) = vault("suggest");
    std::fs::write(dir.join("Bravo.md"), "").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.event(egui::Event::Text(" [[".into()));
    h.run();
    assert!(h.state().suggest.is_open());
    h.event(egui::Event::Text("b".into()));
    h.run();
    let names: Vec<String> = h.state().suggest.items.iter().map(|i| i.name.clone()).collect();
    assert_eq!(names, ["B", "Bravo"]);
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha [[Bravo]]");
    assert!(!h.state().suggest.is_open());

    h.event(egui::Event::Text(" [[".into()));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().suggest.is_open());
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha [[Bravo]] [[\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Insert Template from the palette lists the templates; Enter on one inserts it.
#[test]
fn insert_template_offers_the_templates() {
    let (dir, mut s) = vault("templates");
    std::fs::create_dir_all(dir.join("Templates")).unwrap();
    std::fs::write(dir.join("Templates/Daily.md"), "## {{title}}\n").unwrap();
    std::fs::write(dir.join("Templates/Meeting.md"), "meeting\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("templates.setFolder", &json!({"folder": "Templates"})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("tools.insertTemplate", json!({}));
    h.run();
    let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone());
    assert_eq!(items, Some(vec!["Daily".to_string(), "Meeting".to_string()]));
    // The palette's field (the note's title is a text field too).
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().expect("the palette's field").type_text("ting");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette.is_none());
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalphameeting");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Search the Bookmarks lists the bookmarks that open, after their groups; Enter on one opens
/// it.
#[test]
fn the_bookmarks_are_searched_from_the_palette() {
    let (dir, mut s) = vault("bookmark-search");
    std::fs::write(dir.join("B.md"), "beta").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("bookmark.toggleFile", &json!({"path": "A.md"})).unwrap();
    s.run("bookmark.addGroup", &json!({"title": "Work"})).unwrap();
    s.run("bookmark.toggleFile", &json!({"path": "B.md"})).unwrap();
    s.run("bookmark.move", &json!({"from": 2, "to": 1, "place": "into"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("bookmark.search", json!({}));
    h.run();
    let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone());
    assert_eq!(items, Some(vec!["A".to_string(), "Work › B".to_string()]));
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().expect("the palette's field").type_text("work");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette.is_none());
    assert_eq!(h.state().session.tab.doc.plain_text(), "beta");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A list with labels beside it (the daily notes' formats, each with today's name): the
/// labels show, the chosen one's value runs.
#[test]
fn the_daily_format_is_chosen_by_its_example() {
    let (dir, mut s) = vault("daily-format");
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("tools.pickDailyFormat", json!({}));
    h.run();
    let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone()).unwrap();
    assert!(items[0].starts_with("YYYY-MM-DD — "), "{items:?}");
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().expect("the palette's field").type_text("YYYYMMDD");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.options.daily_format, "YYYYMMDD");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The release notes open in a window of their own; the footnotes in the right panel, a click
/// on one going to it; the context menu at the caret from the keyboard, Escape closing it.
#[test]
fn release_notes_footnotes_and_the_caret_menu_show() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("Text[^a].\n\n[^a]: The note.").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("app.releaseNotes", json!({"count": 3}));
    h.run();
    assert!(h.query_by_label("Release Notes").is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().release_notes.is_none());

    h.state_mut().run("workspace.showFootnotes", json!({}));
    h.run();
    h.get_by_label("1. The note.").click();
    h.run();
    assert_eq!(h.state().session.tab.sel.focus.block, 2);

    h.state_mut().run("editor.contextMenu", json!({}));
    h.run();
    h.run();
    assert!(h.state().editor.caret_menu.is_open());
    assert!(h.query_by_label("Copy link to block").is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().editor.caret_menu.is_open());
}

/// A note's pictures: full screen one at a time, the arrows going from one to the next;
/// copied from the menu of a right click on one.
#[test]
fn a_notes_pictures_show_full_screen_and_are_copied() {
    let dir = temp_root().join(format!("pyrite-ui-lightbox-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, shade) in [("a.png", 40u8), ("b.png", 200)] {
        image::RgbaImage::from_pixel(8, 6, image::Rgba([shade, shade, shade, 255])).save(dir.join(name)).unwrap();
    }
    std::fs::write(dir.join("Trip.md"), "# Trip\n\n![[a.png]]\n\n![[b.png]]\n").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Trip.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("embed.lightbox", json!({"line": 2}));
    h.run();
    let caption = |h: &Harness<'static, App>| h.state().lightbox.as_ref().map(lightbox::Lightbox::caption);
    assert_eq!(caption(&h).as_deref(), Some("a.png  1 / 2"));
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(caption(&h).as_deref(), Some("b.png  2 / 2"));
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(caption(&h).as_deref(), Some("b.png  2 / 2"), "the last stays");
    h.get_by_label("‹").click();
    h.run();
    assert_eq!(caption(&h).as_deref(), Some("a.png  1 / 2"));
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().lightbox.is_none());

    // The menu at the caret, on a picture's line: copy it.
    h.state_mut().session.tab.sel = pyrite_engine::Selection::caret(pyrite_engine::model::Pos::new(4, 0));
    h.state_mut().run("editor.contextMenu", json!({}));
    h.run();
    h.run();
    h.get_by_label("Copy picture").click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyImage(i) if i.size == [8, 6] && i.pixels[0].r() == 200));
    assert!(copied, "{:?}", h.output().platform_output.commands.len());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The backlinks at a note's foot (Settings › Editor): the notes linking to it, under its
/// text; a click opens one.
#[test]
fn the_backlinks_show_at_the_notes_foot() {
    let dir = temp_root().join(format!("pyrite-ui-foot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("Target.md"), "the target").unwrap();
    std::fs::write(dir.join("sub/Source.md"), "see [[Target]]").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Target.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    // The side panel's backlinks may say it too: one more says it at the foot.
    let before = h.get_all_by_label("Linked mentions").count();
    let sources = h.get_all_by_label("Source").count();
    h.state_mut().run("link.setBacklinksInDocument", json!({"value": true}));
    h.run();
    h.run();
    assert_eq!(h.get_all_by_label("Linked mentions").count(), before + 1);
    assert_eq!(h.get_all_by_label("Source").count(), sources + 1);
    h.get_all_by_label("Source").last().unwrap().click();
    h.run();
    let open = h.state().session.tab.path.clone().unwrap();
    assert!(open.ends_with("sub/Source.md"), "{open:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An on/off setting is a switch that shows when it is off too (owner's review, 2026-11-04:
/// an unticked box drew nothing): its track has a colour of its own, the accent when on. A
/// click on the switch or on the setting's name flips it.
#[test]
fn an_off_setting_shows_its_switch() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_by_label("Editor").click();
    h.run();
    use egui_kittest::kittest::NodeT;
    let switch = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Strict line breaks");
    assert_eq!(switch.accesskit_node().toggled(), Some(egui::accesskit::Toggled::False));
    switch.click();
    h.run();
    assert!(h.state().session.options.strict_line_breaks);
    h.get_by_role_and_label(egui::accesskit::Role::Label, "Strict line breaks").click();
    h.run();
    assert!(!h.state().session.options.strict_line_breaks);
    for dark in [false, true] {
        let scheme = if dark { "dark" } else { "light" };
        h.state_mut().run("appearance.setScheme", json!({ "scheme": scheme }));
        h.run();
        let look = &mut h.state_mut().look;
        let dialog = look.style(&[Node::new("palette")]).background;
        let off = look.style(&[Node::new("switch")]);
        let on = look.style(&[Node::with("switch", &["is-enabled"])]);
        assert!(off.background.a > 0 && off.background != dialog, "{scheme}: {:?}", off.background);
        assert!(on.background != off.background && on.color != on.background, "{scheme}");
    }
}

/// The status bar puts a line between its parts only, and shows a note's word count and view
/// only for a note (owner's review, 2026-11-04: a line after the view led to nothing, and the
/// graph showed "0 words · Source").
#[test]
fn the_status_bar_shows_what_belongs_to_the_tab() {
    let (dir, mut s) = vault("status");
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    s.status.clear();
    let mut h = harness(s);
    h.run();
    assert_eq!(h.state().status_parts(), ["2 words", "Live Preview"]);
    h.state_mut().session.status = "Saved".into();
    assert_eq!(h.state().status_parts(), ["2 words", "Live Preview", "Saved"]);
    h.state_mut().session.status.clear();
    h.state_mut().run("graph.openGlobal", json!({}));
    h.run_steps(3);
    assert!(h.state().status_parts().is_empty(), "{:?}", h.state().status_parts());
    h.state_mut().run("workspace.newTab", json!({}));
    h.run();
    assert!(h.state().status_parts().is_empty(), "{:?}", h.state().status_parts());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The shortcut hints keep clear of the status bar's left end in a narrow window: only those
/// that fit are shown (seen on 2026-12-14 at 800 points: « Live Preview » ran into the first
/// hint, egui's spacing between widgets having gone uncounted).
#[test]
fn the_hints_leave_the_status_bars_left_end_clear() {
    for width in (640..=1000).step_by(30) {
        let (dir, mut s) = vault(&format!("hints-{width}"));
        s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
        let mut h = Harness::builder().with_size(egui::vec2(width as f32, 500.0)).build_ui_state(
            |ui, app: &mut App| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            App::new(s),
        );
        h.run();
        let left_end = h.get_by_label("Live Preview").rect().right();
        let first_hint = h.query_all_by_label_contains("Ctrl+").map(|n| n.rect().left()).fold(f32::MAX, f32::min);
        // At least a separator's room: they ran 4.5 points apart before.
        let gap = first_hint - left_end;
        assert!(gap >= 12.0, "{width}: the hints start {gap} points after the view's name");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The status bar's view is Obsidian's editing status (#35, M27): a click lists the views, the
/// one shown checked, and the one picked shows.
#[test]
fn the_status_bar_changes_the_view() {
    let (dir, mut s) = vault("status-mode");
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_label("Live Preview").click();
    h.run();
    h.get_by_label("Source").click();
    h.run();
    assert_eq!(h.state().session.appearance.mode, Mode::Source);
    assert!(h.state().status_parts().iter().any(|p| p == "Source"), "{:?}", h.state().status_parts());
    h.get_by_label("Source").click();
    h.run();
    h.get_by_label("Reading").click();
    h.run();
    assert_eq!(h.state().session.appearance.mode, Mode::Reading);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The palette, nothing typed: the commands last run from it first, and not the keyboard's
/// own and the agents' (Move Left, Set Selection…), which a search still finds (owner's
/// review, 2026-11-04).
#[test]
fn the_palette_lists_recent_commands_first() {
    let mut s = Session::new(sample_document());
    s.run("select.text", &json!({"text": "command"})).unwrap();
    let mut h = harness(s);
    h.run();
    let first = |h: &Harness<'static, App>, q: &str| h.state().palette_commands(q).first().map(|c| c.id);
    assert!(h.state().palette_commands("").iter().all(|c| !["Keyboard", "Agents"].contains(&c.location)));
    assert!(h.state().palette_commands("move left").iter().any(|c| c.id == "caret.left"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("bold");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().session.tab.doc.block(1).is_some_and(|b| b.text.contains("**command**")));
    assert_eq!(first(&h, ""), Some("format.bold"));
    // Running another one puts it in front.
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("italic");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let ids: Vec<_> = h.state().palette_commands("").iter().take(2).map(|c| c.id).collect();
    assert_eq!(ids, ["format.italic", "format.bold"]);
    // Pinned commands come before them, in their order (#35, M15).
    h.state_mut().session.run("workspace.setPinnedCommands", &json!({"items": ["graph.open", "file.new"]})).unwrap();
    let ids: Vec<_> = h.state().palette_commands("").iter().take(3).map(|c| c.id).collect();
    assert_eq!(ids, ["graph.open", "file.new", "format.italic"]);
}

/// The palette's recent commands outlast the session (#5); a command that no longer exists
/// is forgotten.
#[test]
fn the_palette_remembers_recent_commands_between_sessions() {
    let dir = temp_root().join(format!("pyrite-recent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("commands.json");
    let mut s = Session::new(sample_document());
    s.remember_commands(Some(file.clone()));
    s.command_ran("format.bold");
    s.command_ran("format.italic");
    let text = std::fs::read_to_string(&file).unwrap().replace("format.bold", "format.gone");
    std::fs::write(&file, text).unwrap();

    let mut s = Session::new(sample_document());
    s.remember_commands(Some(file.clone()));
    let h = harness(s);
    let first: Vec<_> = h.state().palette_commands("").iter().take(1).map(|c| c.id).collect();
    assert_eq!(first, ["format.italic"]);
    assert_eq!(h.state().session.recent_commands, ["format.italic"]);
    // An unreadable file is an empty list, not an error.
    std::fs::write(&file, "not json").unwrap();
    let mut s = Session::new(sample_document());
    s.remember_commands(Some(file));
    assert!(s.recent_commands.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The explorer's header: the vault's name, then icon buttons (new note, new folder, fold or
/// unfold every folder) where it had text buttons (owner's review, 2026-11-04).
#[test]
fn the_explorer_folds_every_folder_from_its_header() {
    let (dir, s) = vault("fold-all");
    let mut h = harness(s);
    h.run();
    assert!(h.query_by_label("B").is_some(), "sub/ is open");
    h.get_by_label("Fold All").click();
    h.run();
    assert!(h.query_by_label("B").is_none(), "sub/ is folded");
    h.get_by_label("Unfold All").click();
    h.run();
    assert!(h.query_by_label("B").is_some());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New folder");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New note");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The search panel's field is a box of the theme's (`sidebar input`, `:focus` while typing)
/// with a magnifier, where it was a bare line of grey text (owner's review, 2026-11-04).
#[test]
fn the_search_field_is_a_box() {
    let (dir, mut s) = vault("search-field");
    s.run("workspace.showSearch", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).click();
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("alpha");
    h.run();
    assert_eq!(h.state().session.search_query, "alpha");
    let look = &mut h.state_mut().look;
    let rest = look.style(&[crate::shell::EXPLORER, Node::new("input")]);
    let focus = look.style(&[crate::shell::EXPLORER, Node::new("input").state(pyrite_engine::style::State::FOCUS)]);
    assert!(rest.has_border() && rest.padding.left > rest.padding.right, "room for the magnifier");
    assert_ne!(rest.border_color.top, focus.border_color.top);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The graph's legend says what its colours stand for: each top-level folder's colour group,
/// missing notes, tags (owner's review, 2026-11-04).
#[test]
fn the_graph_has_a_legend_of_its_colours() {
    let (dir, s) = vault("legend");
    std::fs::write(dir.join("A.md"), "# A\nalpha [[Ghost]] #tag\n").unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("vault.refresh", json!({}));
    h.state_mut().run("graph.openGlobal", json!({"tags": true, "unresolved": true}));
    h.run_steps(3);
    let names: Vec<String> = h.state().graph.legend().into_iter().map(|(_, n)| n).collect();
    assert_eq!(names, ["sub", "Missing notes", "Tags"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What egui fills with its widgets' `bg_fill` (a slider's rail: Settings › Font size) shows
/// on the panels, in both schemes; buttons keep the theme's background (none by default).
#[test]
fn sliders_show_their_rail() {
    for scheme in ["light", "dark"] {
        let mut s = Session::new(sample_document());
        s.run("appearance.setScheme", &json!({ "scheme": scheme })).unwrap();
        let mut h = harness(s);
        h.run();
        let theme = if scheme == "dark" { egui::Theme::Dark } else { egui::Theme::Light };
        let style = h.ctx.style_of(theme);
        let (w, panel) = (style.visuals.widgets.inactive, style.visuals.panel_fill);
        assert!(w.bg_fill.a() > 0 && w.bg_fill != panel, "{scheme}: {:?}", w.bg_fill);
        assert_eq!(w.weak_bg_fill, egui::Color32::TRANSPARENT, "{scheme}: buttons");
    }
}

/// A text setting runs its command when typing ends (Enter), not at each key.
#[test]
fn a_text_setting_runs_its_command_on_enter() {
    let mut h = harness(no_properties());
    h.run();
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_all_by_label("Files and links").next().unwrap().click();
    h.run();
    // The first text field of the section (after the settings' search): the folder for new
    // notes.
    h.get_all_by_role(egui::accesskit::Role::TextInput).nth(1).unwrap().click();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).nth(1).unwrap().type_text("Inbox");
    h.run();
    assert_eq!(h.state().session.options.new_note_folder, "");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.options.new_note_folder, "Inbox");
    assert_eq!(h.state().session.options.new_note_location, pyrite_engine::options::NewNoteLocation::Folder);
}

/// Attachments in a subfolder (Obsidian 1.15.1's choice): the subfolder's name shows under the
/// choice, and typing another keeps the choice.
#[test]
fn the_attachments_subfolder_is_named_under_its_choice() {
    let mut h = harness(no_properties());
    h.run();
    h.state_mut().run("files.setAttachmentFolder", json!({"location": "subfolder"}));
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_all_by_label("Files and links").next().unwrap().click();
    h.run();
    h.get_by_label("Subfolder name");
    // After the settings' search, the folder and the name of new notes: the subfolder's name.
    let field = 3;
    h.get_all_by_role(egui::accesskit::Role::TextInput).nth(field).unwrap().click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_all_by_role(egui::accesskit::Role::TextInput).nth(field).unwrap().type_text("pics");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.options.attachment_folder, "./pics");
}

/// Mod+O: the Quick Switcher finds a note by name, Enter opens it.
#[test]
fn the_quick_switcher_opens_a_note() {
    let (dir, s) = vault("switcher");
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    h.run();
    assert!(h.state().palette.as_ref().is_some_and(|p| p.notes));
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("b");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("sub/B.md")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Typing in a note with a file saves it once typing pauses.
#[test]
fn notes_are_saved_after_a_pause_in_typing() {
    let (dir, mut s) = vault("autosave");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.input_mut().time = Some(10.0);
    h.run();
    h.event(egui::Event::Text("!".into()));
    h.step();
    assert!(h.state().session.tab.dirty);
    h.input_mut().time = Some(11.0);
    h.step();
    assert!(h.state().session.tab.dirty, "saved too early");
    h.input_mut().time = Some(12.5);
    h.step();
    assert!(!h.state().session.tab.dirty);
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "# A\nalpha!\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A command run from the palette's form of parameters is the window's like any other: its
/// edit is saved once typing pauses (it bypassed the window's rules, and stayed unsaved).
#[test]
fn an_edit_from_the_palettes_form_is_saved_after_a_pause() {
    let (dir, mut s) = vault("form-autosave");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.input_mut().time = Some(10.0);
    h.run();
    h.state_mut().ask_params("text.insert", r#"{"text": "?"}"#);
    h.run();
    h.key_press(Key::Enter);
    h.step();
    assert!(h.state().palette.is_none(), "the form ran and closed");
    assert!(h.state().session.tab.dirty);
    h.input_mut().time = Some(12.5);
    h.step();
    assert!(!h.state().session.tab.dirty);
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "# A\nalpha?\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « A note changed outside Pyrite »: autosave never writes over a change made
/// by another program; the window asks, and "Keep both" keeps each version.
#[test]
fn autosave_asks_before_overwriting_an_outside_change() {
    let (dir, mut s) = vault("outside");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.input_mut().time = Some(10.0);
    h.run();
    h.event(egui::Event::Text("!".into()));
    h.step();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(dir.join("A.md"), "theirs\n").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
    std::fs::File::options().write(true).open(dir.join("A.md")).unwrap().set_modified(later).unwrap();
    h.input_mut().time = Some(12.5);
    h.step();
    h.step();
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "theirs\n");
    assert!(h.state().session.disk.conflict.is_some());
    h.get_by_label("Keep both").click();
    h.run();
    assert!(h.state().session.disk.conflict.is_none());
    assert_eq!(h.state().session.tab.doc.plain_text(), "theirs");
    let copies: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str().map(String::from))
        .filter(|n| n.contains("(conflict"))
        .collect();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(std::fs::read_to_string(dir.join(&copies[0])).unwrap(), "# A\nalpha!\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The explorer's New note button creates `Untitled.md` and opens it; Delete asks first and
/// sends the note to the vault's trash.
#[test]
fn notes_are_created_and_deleted_from_the_explorer() {
    let (dir, s) = vault("manage");
    let mut h = harness(s);
    h.run();
    h.get_by_label("New note").click();
    h.run();
    assert!(dir.join("Untitled.md").exists());
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Untitled.md")));
    h.state_mut().panel_ask(Ask::Delete("A.md".into()));
    h.run();
    assert!(dir.join("A.md").exists(), "deleted before confirming");
    h.get_by_label("Delete").click();
    h.run();
    assert!(!dir.join("A.md").exists() && dir.join(".trash/A.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Without a vault, "Open a vault…" shows the folder picker. Its field takes a path: the
/// folders completing it are listed, Tab goes into the one chosen, Enter opens it as the
/// vault (owner's request, 2026-10: the picker works from the keyboard).
#[test]
fn the_vault_picker_opens_a_folder() {
    let (dir, _) = vault("picker");
    std::fs::create_dir_all(dir.join("sub/deeper")).unwrap();
    std::fs::create_dir_all(dir.join("other")).unwrap();
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.get_by_label("Open a vault…").click();
    h.run();
    assert!(h.state().picker.is_some());
    // A folder of our own: the home folder may hold anything.
    h.state_mut().browse(Some(dir.to_str().unwrap().to_string()));
    h.run();
    h.get_by_label("other");
    h.input_mut().events.push(egui::Event::Text("su".into()));
    h.run();
    assert!(h.query_by_label("other").is_none(), "only the folders holding \"su\"");
    h.key_press(Key::Tab);
    h.run();
    let input = h.state().picker.as_ref().unwrap().input.clone();
    assert!(input.ends_with(&format!("sub{}", std::path::MAIN_SEPARATOR)), "{input}");
    h.get_by_label("deeper");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().picker.is_none());
    assert_eq!(h.state().session.vault_root.as_deref(), Some(dir.join("sub").as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A few frames, until the system's dialog (on its own thread) has answered.
fn wait_for_dialog(h: &mut Harness<'static, App>) {
    for _ in 0..100 {
        h.step();
        if h.state().picking.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
}

/// With the system's folder dialog, the picker offers it: the folder it gives opens as the
/// vault; cancelling it leaves the picker open. It runs on its own thread, so the window
/// keeps answering meanwhile.
#[test]
fn the_vault_picker_offers_the_system_dialog() {
    let mut h = harness(Session::new(sample_document()));
    h.state_mut().pick_folder = Some(|_| None);
    h.state_mut().browse(None);
    h.run();
    h.get_by_label("Open folder as vault…").click();
    wait_for_dialog(&mut h);
    assert!(h.state().picker.is_some() && h.state().session.vault_root.is_none());
    h.state_mut().pick_folder = Some(|_| {
        let (dir, _) = vault("system-dialog");
        Some(dir)
    });
    h.get_by_label("Open folder as vault…").click();
    wait_for_dialog(&mut h);
    assert!(h.state().picker.is_none());
    let root = h.state().session.vault_root.clone().unwrap();
    assert!(root.to_string_lossy().contains("system-dialog"), "{root:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The picker lists the vaults opened lately first: a click reopens one; "Remove from list"
/// forgets it (its folder stays).
#[test]
fn the_vault_picker_offers_the_recent_vaults() {
    let (dir, _) = vault("recent");
    let list = dir.with_extension("cache").join(pyrite_engine::recent::FILE);
    let _ = std::fs::remove_dir_all(list.parent().unwrap());
    let mut s = Session::new(sample_document());
    s.recent_vaults = Some(list.clone());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.vault_root = None;
    let mut h = harness(s);
    h.run();
    h.get_by_label("Open a vault…").click();
    h.run();
    let name = dir.file_name().unwrap().to_str().unwrap().to_string();
    assert!(h.query_by_label("Recent vaults").is_some());
    h.get_all_by_label(&name).next().unwrap().click();
    h.run();
    assert!(h.state().picker.is_none());
    assert_eq!(h.state().session.vault_root.as_deref(), Some(dir.as_path()));
    // The left panel's vault switcher: Manage vaults… is the picker.
    h.get_by_label("Switch vault").click();
    h.run();
    h.get_by_label("Manage vaults…").click();
    h.run();
    assert!(h.query_by_label(&format!("{name}   (open)")).is_some());
    h.get_by_label("Remove from list").click();
    h.run();
    assert!(h.query_by_label("Recent vaults").is_none());
    assert!(dir.is_dir());
    let _ = std::fs::remove_dir_all(list.parent().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a phone (owner's bug, 2026-12-15), the vault picker fits the window: a recent vault
/// whose path is 200 characters long shows that path elided, its name and buttons stay on
/// the screen.
#[test]
fn on_a_phone_the_vault_picker_fits_a_long_path() {
    let base = temp_root().join(format!("pyrite-ui-long-path-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("d".repeat(60)).join("e".repeat(60)).join("f".repeat(60)).join("Coffre");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    assert!(dir.to_str().unwrap().chars().count() >= 200);
    let list = base.join("recent.json");
    let mut s = Session::new(sample_document());
    s.recent_vaults = Some(list);
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.vault_root = None;
    let mut h = Harness::builder().with_size(egui::vec2(412.0, 900.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.state_mut().browse(None);
    h.run();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(412.0, 900.0));
    for node in [h.get_by_label("Coffre"), h.get_by_label("Remove from list"), h.get_by_label("Create new vault…")] {
        let rect = node.rect();
        assert!(screen.contains_rect(rect), "{rect:?} is off the screen {screen:?}");
    }
    let path = h.get_by_label(dir.to_str().unwrap()).rect();
    assert!(screen.contains_rect(path), "the path {path:?} is off the screen {screen:?}");
    let _ = std::fs::remove_dir_all(&base);
}

/// On a wide window (1200 points), a recent vault in the picker is one row: its name, its path
/// and « Remove from list » lie side by side, not stacked as on a phone.
#[test]
fn on_a_wide_window_a_recent_vault_is_one_row() {
    let base = temp_root().join(format!("pyrite-ui-wide-row-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("Coffre");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    let mut s = Session::new(sample_document());
    s.recent_vaults = Some(base.join("recent.json"));
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.vault_root = None;
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s),
    );
    h.state_mut().browse(None);
    h.run();
    let name = h.get_by_label("Coffre").rect();
    let path = h.get_by_label(dir.to_str().unwrap()).rect();
    let remove = h.get_by_label("Remove from list").rect();
    let same_row = |a: egui::Rect, b: egui::Rect| a.min.y < b.max.y && b.min.y < a.max.y;
    assert!(same_row(name, path) && same_row(path, remove), "one row: {name:?} {path:?} {remove:?}");
    assert!(name.max.x <= path.min.x && path.max.x <= remove.min.x, "in that order, left to right");
    let _ = std::fs::remove_dir_all(&base);
}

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

/// Owner's bug: Down moves to the next visual row, and Up comes back.
#[test]
fn up_and_down_move_the_caret_between_lines() {
    let mut s = Session::new(sample_document());
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 3}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(h.state().session.tab.sel.focus.block, 2);
    h.key_press(Key::ArrowUp);
    h.run();
    assert_eq!(h.state().session.tab.sel.focus.block, 1);
    assert_eq!(h.state().session.tab.sel.focus.off, 3);
}

/// Owner's request (2026-12-10): Home and End go to the ends of the caret's row on screen
/// in a line shown on several; on its first row, Home goes to the first word past the list's
/// mark, then to the line's start.
#[test]
fn home_and_end_go_to_the_ends_of_the_row_on_screen() {
    let line = format!("- {}end", "word ".repeat(80));
    let mut s = Session::new(pyrite_engine::model::Document::from_text(&line).unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let off = |h: &Harness<'static, App>| h.state().session.tab.sel.focus.off;
    let press = |h: &mut Harness<'static, App>, key| {
        h.key_press(key);
        h.run();
    };
    press(&mut h, Key::End);
    let row_end = off(&h);
    assert!(row_end < line.len(), "the first row's end, not the line's: {row_end}");
    assert_eq!(line.get(row_end..=row_end), Some(" "), "before the space the row breaks after");
    press(&mut h, Key::End);
    assert_eq!(off(&h), row_end, "End again stays");
    press(&mut h, Key::Home);
    assert_eq!(off(&h), 2, "the first word");
    press(&mut h, Key::Home);
    assert_eq!(off(&h), 0, "the line's start");
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.run();
    press(&mut h, Key::Home);
    let row_start = off(&h);
    assert!(
        row_start > row_end && line.get(row_start - 1..row_start) == Some(" "),
        "the last row's start: {row_start}"
    );
    press(&mut h, Key::Home);
    assert_eq!(off(&h), row_start, "Home again stays on the row");
    press(&mut h, Key::End);
    assert_eq!(off(&h), line.len(), "the last row ends with the line");
}

/// Owner's bug: Ctrl+arrows move by word and paragraph, Ctrl+Shift extends, Ctrl+Backspace
/// and Ctrl+Delete delete a word.
#[test]
fn ctrl_keys_move_and_delete_by_word_and_paragraph() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("one two three\n\nnext para").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let focus = |h: &egui_kittest::Harness<'_, App>| h.state().session.tab.sel.focus;
    // Words take Ctrl, or Option on a Mac, where Cmd+arrows go to the ends of the line.
    let word = if cfg!(target_os = "macos") { Modifiers::ALT } else { Modifiers::COMMAND };
    h.key_press_modifiers(word, Key::ArrowRight);
    h.run();
    assert_eq!((focus(&h).block, focus(&h).off), (0, 3));
    h.key_press_modifiers(word | Modifiers::SHIFT, Key::ArrowRight);
    h.run();
    assert_eq!(h.state().session.selected_text(), " two");
    h.key_press_modifiers(word, Key::ArrowLeft);
    h.run();
    assert_eq!((focus(&h).block, focus(&h).off), (0, 4));
    h.key_press_modifiers(Modifiers::COMMAND, Key::ArrowDown);
    h.run();
    assert_eq!((focus(&h).block, focus(&h).off), (2, 0));
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowUp);
    h.run();
    assert_eq!((focus(&h).block, focus(&h).off), (0, 0));
    assert_eq!(h.state().session.tab.sel.anchor.block, 2);
    h.key_press(Key::ArrowLeft);
    h.run();
    h.key_press_modifiers(word, Key::Delete);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), " two three\n\nnext para");
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.run();
    h.key_press_modifiers(word, Key::Backspace);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), " two three\n\nnext ");
}

/// Owner's bug: the palette's arrows move the selection, Enter runs the command.
#[test]
fn the_palette_moves_with_arrows_and_runs_with_enter() {
    let mut h = harness(no_properties());
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    assert!(h.state().palette.is_some());
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("light/dark");
    h.run();
    h.key_press(Key::ArrowDown);
    h.key_press(Key::ArrowUp);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette.is_none());
    // The toggle leaves the default dark scheme.
    assert_eq!(h.state().session.appearance.scheme(), pyrite_engine::style::Scheme::Light);
}

/// A command with required parameters asks for them instead of running with none.
#[test]
fn the_palette_asks_for_required_parameters() {
    let mut s = no_properties();
    s.run("select.text", &json!({"text": "command"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("Replace in File");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette.as_ref().is_some_and(|p| p.params.is_some()));
    let before = h.state().session.tab.doc.plain_text();
    assert!(before.contains("command"));
}

/// Owner's bug « Merged top bar »: one bar at the top holds the left panel's toggle, the
/// tabs and the right panel's toggle; the toggles collapse the panels (commands) and the
/// ribbon stays, down the left side under the left toggle, with Settings and Help at its
/// foot while the panel is collapsed.
#[test]
fn the_title_bar_holds_the_tabs_and_the_panel_toggles() {
    let (dir, mut s) = vault("titlebar");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let bar = h.state().title_rect.unwrap().bottom();
    // The tab is in the title bar, right of the explorer (the explorer has an "A" too).
    let tab_of = |h: &Harness<'static, App>| {
        let top: Vec<egui::Rect> =
            h.get_all_by_label("A").map(|n| n.rect()).filter(|r| r.bottom() <= bar + 0.5).collect();
        assert_eq!(top.len(), 1, "{top:?}");
        top[0]
    };
    let tab = tab_of(&h);
    assert!(tab.bottom() <= bar + 0.5, "the tab {tab:?} is in the title bar ({bar})");
    assert!(tab.left() > 200.0, "{tab:?}");
    let new_tab = h.get_by_label("New tab").rect();
    assert!(new_tab.bottom() <= bar + 0.5);
    // The left toggle is above the ribbon, whose buttons run down.
    let toggle = h.get_by_label("Toggle Left Sidebar").rect();
    let ribbon: Vec<egui::Rect> = ["New Note", "Undo", "Redo", "Open Quick Switcher", "Open Today's Daily Note"]
        .iter()
        .map(|l| h.get_by_label(l).rect())
        .collect();
    assert!(toggle.bottom() <= bar + 0.5);
    for (above, below) in std::iter::once(&toggle).chain(&ribbon).zip(&ribbon) {
        assert!((above.center().x - below.center().x).abs() < 1.0, "{above:?} over {below:?}");
        assert!(above.bottom() <= below.top(), "{above:?} over {below:?}");
    }
    for label in ["New Canvas", "Open Command Palette", "Open Graph", "Toggle Right Sidebar", "Toggle Reading View"] {
        h.get_by_label(label);
    }
    // Settings and Help: once each, at the left panel's foot.
    assert_eq!(h.get_all_by_label("Open Settings").count(), 1);
    assert!(h.get_by_label("Open Help").rect().top() > 400.0);
    // Collapse the left panel: the ribbon stays, Settings and Help go to its foot.
    h.get_by_label("Toggle Left Sidebar").click();
    h.run();
    assert!(!h.state().session.workspace.left_sidebar);
    assert!(h.query_by_label("Manage vaults…").is_none());
    let foot = h.get_by_label("Open Settings").rect();
    assert!((foot.center().x - toggle.center().x).abs() < 1.0 && foot.top() > 400.0, "{foot:?}");
    assert!((h.get_by_label("New Note").rect().center().x - toggle.center().x).abs() < 1.0);
    // The tab follows its pane, now along the ribbon.
    assert!(tab_of(&h).left() < 160.0);
    h.get_by_label("Toggle Left Sidebar").click();
    h.run();
    assert!(h.state().session.workspace.left_sidebar);
    h.get_by_label("Toggle Right Sidebar").click();
    h.run();
    assert!(!h.state().session.workspace.right_sidebar);
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Panes side by side both have their tabs in the title bar; a pane under another keeps
/// its own tab bar.
#[test]
fn panes_along_the_top_have_their_tabs_in_the_title_bar() {
    let (dir, mut s) = vault("titlebar-panes");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("workspace.splitVertical", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let bar = h.state().title_rect.unwrap().bottom();
    // The New Tab buttons (square; the split's empty tab is called "New tab" too).
    let buttons = |h: &Harness<'static, App>| -> Vec<egui::Rect> {
        h.get_all_by_label("New tab").map(|n| n.rect()).filter(|r| r.width() < 40.0).collect()
    };
    let tops = buttons(&h);
    assert_eq!(tops.len(), 2);
    assert!(tops.iter().all(|r| r.bottom() <= bar + 0.5), "{tops:?}");
    h.state_mut().session.run("workspace.splitHorizontal", &json!({})).unwrap();
    h.run();
    let mut all = buttons(&h);
    all.sort_by(|a, b| a.top().total_cmp(&b.top()));
    assert_eq!(all.len(), 3);
    assert!(all[1].bottom() <= bar + 0.5 && all[2].top() > bar + 50.0, "{all:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The ribbon's daily note and canvas buttons: today's note (YYYY-MM-DD), a new board.
#[test]
fn the_ribbon_opens_the_daily_note_and_a_new_canvas() {
    let (dir, s) = vault("ribbon");
    let mut h = harness(s);
    h.run();
    h.get_by_label("Open Today's Daily Note").click();
    h.run();
    let name = h.state().session.tab.path.as_ref().and_then(|p| p.file_name()).unwrap().to_string_lossy().into_owned();
    let date = name.strip_suffix(".md").unwrap();
    assert!(date.len() == 10 && date.chars().nth(4) == Some('-') && date.chars().nth(7) == Some('-'), "{name}");
    assert!(dir.join(&name).exists());
    h.get_by_label("New Canvas").click();
    h.run();
    assert!(h.state().session.tab.canvas.is_some());
    assert!(dir.join("Untitled.canvas").exists());
    h.get_by_label("Open Quick Switcher").click();
    h.run();
    assert!(h.state().palette.as_ref().is_some_and(|p| p.notes));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The left panel's foot: the vault switcher lists the vaults opened, then Manage vaults…
/// (the vault picker); Help opens its window, which runs a command it names.
/// Owner's request (2026-11-04): the vault switcher says a vault is temporary, and what it
/// means.
#[test]
fn the_vault_switcher_says_a_vault_is_temporary() {
    let (dir, mut s) = vault("temporary");
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap(), "temporary": true})).unwrap();
    let mut h = harness(s);
    h.run();
    // The switcher (its value) and the file explorer's heading.
    let shown = format!("{name} (temporary)");
    assert!(h.query_all_by_value(&shown).count() > 0);
    assert!(h.query_all_by_label(&shown).count() > 0);
    // Opened as an ordinary vault, its name alone.
    h.state_mut().session.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    h.run();
    assert_eq!(h.query_all_by_value(&shown).count() + h.query_all_by_label(&shown).count(), 0);
    assert!(h.query_all_by_value(&name).count() > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_left_panel_ends_with_the_vault_switcher_help_and_settings() {
    let (dir, mut s) = vault("footer");
    let other = temp_root().join(format!("pyrite-ui-footer-other-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&other);
    std::fs::create_dir_all(&other).unwrap();
    s.recent_vaults = Some(other.join("vaults.json"));
    s.run("vault.open", &json!({"path": other.to_str().unwrap()})).unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    // The switcher is as tall as Help and Settings, on the same line (owner's bug).
    let (switch, help, settings) = (
        h.get_by_label("Switch vault").rect(),
        h.get_by_label("Open Help").rect(),
        h.get_by_label("Open Settings").rect(),
    );
    assert!((switch.height() - help.height()).abs() < 0.5, "{switch:?} {help:?}");
    assert!((switch.center().y - help.center().y).abs() < 0.5 && (help.top() - settings.top()).abs() < 0.5);
    h.get_by_label("Switch vault").click();
    h.run();
    let other_name = other.file_name().unwrap().to_string_lossy().into_owned();
    h.get_by_label(&other_name).click();
    h.run();
    assert_eq!(h.state().session.vault_root.as_deref(), Some(other.as_path()));
    // The other vault's note is gone with its vault (bug "changer de coffre").
    assert!(h.state().session.tab.path.is_none() && h.state().session.tab_is_empty());
    assert_eq!(h.state().session.tab_count(), 1);
    h.get_by_label("Switch vault").click();
    h.run();
    h.get_by_label("Manage vaults…").click();
    h.run();
    assert!(h.state().picker.is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().picker.is_none());
    h.get_by_label("Open Help").click();
    h.run();
    assert!(h.state().help.is_some());
    h.get_by_label(&crate::bars::key_label("Mod+P"));
    h.get_all_by_label("Open Command Palette").last().unwrap().click();
    h.run();
    assert!(h.state().help.is_none());
    assert!(h.state().palette.is_some());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&other);
}

/// Without the system's frame, the title bar has the window's buttons; each is a command
/// the window carries out.
#[test]
fn the_window_buttons_minimize_maximize_and_close() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    assert!(h.query_by_label("Minimize Window").is_none(), "only without the system's frame");
    h.state_mut().frameless = true;
    h.run();
    for (label, want) in [
        ("Minimize Window", egui::ViewportCommand::Minimized(true)),
        ("Maximize or Restore Window", egui::ViewportCommand::Maximized(true)),
        ("Close Window", egui::ViewportCommand::Close),
    ] {
        h.get_by_label(label).click();
        h.step();
        h.step();
        let sent = &h.output().viewport_output.get(&egui::ViewportId::ROOT).unwrap().commands;
        assert!(sent.contains(&want), "{label}: {sent:?}");
        h.run();
    }
}

/// The canvas board's buttons are big; Add media from vault offers the vault's pictures,
/// PDFs, sounds and videos, and puts the one chosen on the board.
#[test]
fn the_canvas_adds_a_medium_of_the_vault() {
    let (dir, mut s) = vault("board-media");
    std::fs::write(dir.join("photo.png"), b"not really a png").unwrap();
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    // The board's width alone decides its buttons' size: no right panel taking from it.
    s.run("workspace.toggleRightSidebar", &json!({"value": false})).unwrap();
    let mut h = harness(s);
    h.run();
    let button = h.get_by_label("Add media from vault").rect();
    assert!(button.width() >= 60.0, "{button:?}");
    h.get_by_label("Add media from vault").click();
    h.run();
    let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone());
    assert_eq!(items, Some(vec!["photo.png".to_string()]));
    h.key_press(Key::Enter);
    h.run();
    let nodes = h.state().session.tab.canvas.as_ref().unwrap().canvas.nodes.clone();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].file.as_deref(), Some("photo.png"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Regression (review of 2026-10-23): `vault.tree` was flagged as changing files, so the file
/// explorer, which reads the tree again when files change, read the whole vault from disk at
/// every frame, forever (40 ms a frame on 20,000 notes). Idle frames change nothing now.
#[test]
fn idle_frames_read_nothing_again() {
    let dir = temp_root().join(format!("pyrite-ui-idle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "[[B]]").unwrap();
    std::fs::write(dir.join("B.md"), "back").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run_steps(3);
    let version = h.state().session.files_version;
    h.run_steps(5);
    assert_eq!(h.state().session.files_version, version, "an idle frame told the views to read the files again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A long note lays out only what is in view, with the caret's surroundings; the caret still
/// reaches its end, Page Down goes through it a page at a time, and the view follows.
#[test]
fn a_long_note_lays_out_only_what_is_in_view() {
    let text: String = (0..5_000).map(|i| format!("Line {i} with **some** words\n")).collect();
    let mut h = harness(Session::new(pyrite_engine::model::Document::from_text(&text).unwrap()));
    h.run();
    let placed = h.state().editor.lines.len();
    assert!((1..400).contains(&placed), "{placed} lines placed for a view of 600 points");
    assert_eq!(h.state().editor.lines.first().map(|l| l.block), Some(0));
    // To the end: the last line is placed and shown.
    h.state_mut().session.run("caret.docEnd", &json!({})).unwrap();
    h.state_mut().editor.reveal = true;
    h.run();
    let last = h.state().session.tab.doc.blocks.len() - 1;
    let line = h.state().editor.lines.iter().find(|l| l.block == last).map(|l| l.screen_rect()).expect("placed");
    assert!(line.top() >= 0.0 && line.bottom() <= 600.0, "the last line is in view: {line:?}");
    assert!(h.state().editor.lines.len() < 400);
    // Back to the top, then Page Down a few times: each page moves the caret down by a view.
    h.state_mut().session.run("caret.docStart", &json!({})).unwrap();
    h.state_mut().editor.reveal = true;
    h.run();
    let mut before = 0;
    for _ in 0..3 {
        h.key_press(Key::PageDown);
        h.run();
        let now = h.state().session.tab.sel.focus.block;
        assert!(now > before + 5, "Page Down went from line {before} to {now}");
        before = now;
    }
}

/// Typing in a plain line keeps the note's structure (it costs no new one); a line that
/// changes it (a fence opened) makes it again: the lines below become code.
#[test]
fn typing_in_a_long_note_follows_its_structure() {
    let text: String = (0..3_000).map(|i| format!("Line {i}\n")).collect();
    let mut h = harness(Session::new(pyrite_engine::model::Document::from_text(&text).unwrap()));
    h.run();
    h.state_mut().session.run("select.set", &json!({"anchor": {"block": 3, "off": 0}})).unwrap();
    h.state_mut().session.run("text.insert", &json!({"text": "plain "})).unwrap();
    h.run();
    let shown = |h: &Harness<'static, App>, b: usize| {
        h.state().editor.lines.iter().find(|l| l.block == b).map(|l| l.shown_text().to_string())
    };
    assert_eq!(shown(&h, 3).as_deref(), Some("plain Line 3"));
    // A fence opened on line 3 in Reading view: line 5 is code now (its text as is).
    h.state_mut().session.run("select.set", &json!({"anchor": {"block": 3, "off": 0}})).unwrap();
    h.state_mut().session.run("text.insert", &json!({"text": "```\n"})).unwrap();
    h.state_mut().session.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    h.run();
    assert_eq!(shown(&h, 3), None, "a fence line is hidden in Reading view");
    assert_eq!(shown(&h, 5).as_deref(), Some("Line 4"));
    let family =
        |b: usize| h.state().editor.lines.iter().find(|l| l.block == b).map(|l| l.style().font_family.clone()).unwrap();
    assert_ne!(family(5), family(1), "the lines after the fence are code");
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

/// Owner's bug (2026-11-03): A open, Mod+T, B clicked in the explorer; clicking tab A then
/// tab B, and their close buttons, act on the tab clicked.
#[test]
fn clicking_a_tab_shows_that_tab() {
    let (dir, mut s) = vault("tabclick");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.state_mut().frameless = true;
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::T);
    h.run();
    let b = h.get_by_label("B").rect().center();
    real_click(&mut h, b);
    let s = &h.state().session;
    assert_eq!(s.tabs().iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    assert_eq!(s.tab.doc.plain_text(), "see [[A]]");
    // The tabs are the last "A" and "B" (the explorer lists the notes first).
    let a = h.get_all_by_label("A").last().expect("tab A").rect().center();
    real_click(&mut h, a);
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
    let b = h.get_all_by_label("B").last().expect("tab B").rect().center();
    real_click(&mut h, b);
    assert_eq!(h.state().session.tab.doc.plain_text(), "see [[A]]");
    let a = h.get_all_by_label("A").last().expect("tab A").rect().center();
    h.input_mut().events.push(egui::Event::PointerMoved(a));
    h.run();
    let close = h.get_by_label("Close A").rect().center();
    real_click(&mut h, close);
    let s = &h.state().session;
    assert_eq!(s.tabs().iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["B"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The cause of the bug above: moving the window by its title bar hands the pointer to the
/// window manager, and GNOME never sends the button's release. The next clicks still reach
/// the tab clicked (the app releases the button itself).
#[test]
fn clicks_after_moving_the_window_reach_their_tab() {
    let (dir, mut s) = vault("tabgrab");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "sub/B.md", "newTab": true})).unwrap();
    let mut h = harness(s);
    h.state_mut().frameless = true;
    h.run();
    // Drag the title bar's empty part, right of the tabs; the release never comes.
    let (_, hi) = h.state().title_room.expect("a title bar");
    let y = h.state().title_rect.expect("a title bar").center().y;
    let ground = egui::pos2(hi - 6.0, y);
    pointer(&mut h, ground, None);
    pointer(&mut h, ground, Some(true));
    for dx in [10.0, 20.0, 30.0] {
        pointer(&mut h, ground - egui::vec2(dx, 0.0), None);
    }
    assert!(h.ctx.input(|i| !i.pointer.primary_down()), "the app released the button itself");
    let a = h.get_all_by_label("A").last().expect("tab A").rect().center();
    real_click(&mut h, a);
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
    let b = h.get_all_by_label("B").last().expect("tab B").rect().center();
    real_click(&mut h, b);
    assert_eq!(h.state().session.tab.doc.plain_text(), "see [[A]]");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Only the title bar's bare ground moves the window: a press on a tab that slips a little
/// doesn't hand the pointer to the window manager.
#[test]
fn only_the_bare_title_bar_moves_the_window() {
    let (dir, mut s) = vault("tabslip");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.state_mut().frameless = true;
    h.run();
    let drag = |h: &mut Harness<'static, App>, from: egui::Pos2| {
        let e = |pressed| egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        h.input_mut().events.extend([egui::Event::PointerMoved(from), e(true)]);
        h.run();
        for dx in [10.0, 20.0, 30.0] {
            h.input_mut().events.push(egui::Event::PointerMoved(from + egui::vec2(dx, 0.0)));
            h.run();
        }
        let grabbed = std::mem::take(&mut h.state_mut().grabbed);
        h.input_mut().events.push(e(false));
        h.run();
        grabbed
    };
    let tab = h.get_all_by_label("A").last().expect("tab A").rect().center();
    assert!(!drag(&mut h, tab), "a press on a tab");
    let (_, hi) = h.state().title_room.expect("a title bar");
    let y = h.state().title_rect.expect("a title bar").center().y;
    assert!(drag(&mut h, egui::pos2(hi - 40.0, y)), "a press on the ground");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-11-03): Reading view took Backspace, Delete, Enter, formatting and Undo
/// from the keyboard. The window doesn't change the note there; the commands still run for
/// agents and the command line.
#[test]
fn reading_view_doesnt_edit_the_note() {
    let mut s = Session::new(sample_document());
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let before = s.tab.doc.plain_text();
    let mut h = harness(s);
    h.run();
    for key in [Key::Backspace, Key::Delete, Key::Enter] {
        h.key_press(key);
        h.run();
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::B);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    h.state_mut().run("format.bold", json!({}));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), before);
    // The engine itself still edits in Reading view (CLI, agents).
    h.state_mut().session.run("text.backspace", &json!({})).unwrap();
    assert_ne!(h.state().session.tab.doc.plain_text(), before);
}

/// Owner's request (2026-10): New Note puts the caret in the inline title with its name
/// selected; typing replaces "Untitled", Enter renames the file.
#[test]
fn a_new_note_selects_its_title() {
    let (dir, s) = vault("newtitle");
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    h.run();
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Untitled.md")));
    h.input_mut().events.push(egui::Event::Text("Plan".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let s = &h.state().session;
    assert!(s.tab.path.as_ref().is_some_and(|p| p.ends_with("Plan.md")), "{:?}", s.tab.path);
    assert!(dir.join("Plan.md").exists() && !dir.join("Untitled.md").exists());
    assert_eq!(s.tab.doc.plain_text(), "", "nothing was typed in the note");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The window's shortcuts from the title (owner's bug, 2026-12-02: a new note puts the keyboard
/// in its title, and Mod+P did nothing there): Mod+P opens the palette, the name typed is kept;
/// a key that would change the note (Mod+B) doesn't reach it, and the field's own keys stay
/// the field's (Mod+A selects its text).
#[test]
fn the_palette_opens_from_the_title() {
    let (dir, s) = vault("title-palette");
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    h.run();
    h.run();
    h.input_mut().events.push(egui::Event::Text("Plan".into()));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::B);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "", "Mod+B left the note alone");
    assert!(h.state().palette.is_none());
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    h.run();
    assert!(h.state().palette.is_some(), "Mod+P opens the palette from the title");
    let path = h.state().session.tab.path.clone();
    assert!(path.as_ref().is_some_and(|p| p.ends_with("Plan.md")), "the name typed is kept: {path:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bugs (2026-12-07): a name typed in the note's title, then a click elsewhere (a note
/// of the explorer, the note's own text) renames the note it was typed for.
#[test]
fn a_name_typed_in_the_title_is_kept_on_a_click_elsewhere() {
    let (dir, mut s) = vault("title-click");
    // Notes no link names (a renamed note named by a link asks about its links).
    std::fs::write(dir.join("C.md"), "# C\ngamma\n").unwrap();
    std::fs::write(dir.join("D.md"), "delta\n").unwrap();
    s.run("vault.rebuildCache", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.run();
    let retitle = |h: &mut Harness<'static, App>, name: &str| {
        let title = h.state().editor.title_rect.expect("a title");
        click(h, title.center());
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run();
        h.input_mut().events.push(egui::Event::Text(name.into()));
        h.run();
    };
    // A click on the note's own text.
    retitle(&mut h, "C2");
    let text = h.state().editor.caret_on_screen(&h.state().session.tab.doc, pyrite_engine::model::Pos::new(1, 2));
    click(&mut h, text.expect("on screen").center());
    h.run();
    h.run();
    assert!(dir.join("C2.md").exists(), "renamed on a click in its text");
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("C2.md")));
    // A click on another note of the explorer.
    retitle(&mut h, "C3");
    let row = h.query_all_by_label("D").map(|n| n.rect()).find(|r| r.left() < 260.0).expect("D's row");
    click(&mut h, row.center());
    h.run();
    h.run();
    assert!(dir.join("C3.md").exists(), "renamed on a click in the explorer");
    assert!(dir.join("D.md").exists(), "the note opened keeps its name");
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("D.md")), "and is open");
    assert!(!h.state().dialog_open());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-11-03): after switching vaults the notes painted garbage glyphs. egui
/// rebuilds its glyph atlas when it is 80 % full (a new vault's text fills it) or the scale
/// changes; the editor kept galleys pointing into the old atlas. A rebuilt atlas now lays
/// the lines out again.
#[test]
fn a_rebuilt_glyph_atlas_lays_the_text_out_again() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.run();
    assert_eq!(h.state().editor.laid_out, 0, "the layouts are cached");
    // The atlas was fuller at the last frame than now: egui rebuilt it.
    let scale = h.ctx.pixels_per_point();
    h.state_mut().look.note_atlas((1.0, scale));
    h.step();
    assert!(h.state().editor.laid_out > 0, "the lines were laid out again");
    h.step();
    assert_eq!(h.state().editor.laid_out, 0, "and cached again");
    // A new scale is a new atlas too.
    h.state_mut().look.note_atlas((0.0, scale * 2.0));
    h.step();
    assert!(h.state().editor.laid_out > 0);
}

/// Owner's request (2026-11-03): a confirmation opens with its default button focused, so
/// Enter confirms; Tab then Enter takes the other button (Pyrite works with the keyboard alone).
#[test]
fn confirmations_have_their_default_button_focused() {
    let (dir, s) = vault("confirmfocus");
    let mut h = harness(s);
    h.run();
    h.state_mut().confirm_delete = Some((vec!["A.md".into()], json!({"path": "A.md"})));
    h.run();
    h.key_press(Key::Tab);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().confirm_delete.is_none() && dir.join("A.md").exists(), "Tab, Enter: Cancel");
    h.state_mut().confirm_delete = Some((vec!["A.md".into()], json!({"path": "A.md"})));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().confirm_delete.is_none());
    assert!(!dir.join("A.md").exists(), "Enter: Delete");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (found on the phone, 2026-12-15): the palette preselects the last command, so
/// palette and Enter deleted the open note. Deleting a file asks first, from the palette too;
/// Escape cancels and the file stays.
#[test]
fn deleting_from_the_palette_asks_first() {
    let (dir, mut s) = vault("palettedelete");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().expect("the palette's field").type_text("Delete file");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette.is_none());
    assert_eq!(h.state().confirm_delete.as_ref().map(|(names, _)| names.clone()), Some(vec!["A.md".to_string()]));
    assert!(dir.join("A.md").exists(), "not yet deleted");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().confirm_delete.is_none() && dir.join("A.md").exists(), "Escape: Cancel");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The dialog's Delete (its default button, so Enter) sends the file to the vault's .trash, and
/// the note's own run keeps its effects (the tab closes).
#[test]
fn the_delete_dialog_moves_the_file_to_the_trash() {
    let (dir, mut s) = vault("deletedialog");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.delete", json!({"path": "A.md"}));
    h.run();
    assert!(h.state().confirm_delete.is_some() && dir.join("A.md").exists());
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().confirm_delete.is_none());
    assert!(!dir.join("A.md").exists() && dir.join(".trash/A.md").exists(), "Enter: Delete, to .trash");
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Don't ask again" in the delete dialog turns Confirm file deletion off, so the next delete
/// runs at once.
#[test]
fn dont_ask_again_turns_the_confirmation_off() {
    let (dir, mut s) = vault("dontaskdelete");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.delete", json!({"path": "A.md"}));
    h.run();
    h.get_by_label("Don't ask again").click();
    h.run();
    // Clicked, not Enter: the checkbox has the keyboard now.
    h.get_by_label("Delete").click();
    h.run();
    assert!(!dir.join("A.md").exists() && dir.join(".trash/A.md").exists());
    assert!(!h.state().session.options.confirm_delete, "the setting is off");
    h.state_mut().run("file.delete", json!({"path": "sub/B.md"}));
    h.run();
    assert!(h.state().confirm_delete.is_none() && dir.join(".trash/B.md").exists(), "no dialog this time");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Default file to open: choosing a specific file lets the user pick the note; the other
/// choices pick nothing.
#[test]
fn a_specific_default_file_is_picked() {
    let (dir, s) = vault("startupfile");
    let mut h = harness(s);
    h.run();
    h.state_mut().run("files.setDefaultFile", json!({"open": "daily"}));
    h.run();
    assert!(h.state().palette.is_none(), "nothing to pick");
    h.state_mut().run("files.setDefaultFile", json!({"open": "file"}));
    h.run();
    let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone());
    assert_eq!(items, Some(vec!["sub/B.md".to_string(), "A.md".to_string()]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Delete attachments with the note asks (Obsidian 1.15.1's default): once the note is deleted,
/// the window asks whether the attachments only it used go too; Enter deletes them, Escape
/// keeps them.
#[test]
fn deleting_a_note_asks_about_its_attachments() {
    let (dir, mut s) = vault("askattach");
    for f in ["a.png", "b.png"] {
        std::fs::write(dir.join(f), b"png").unwrap();
    }
    std::fs::write(dir.join("C.md"), "![[a.png]]").unwrap();
    std::fs::write(dir.join("D.md"), "![[b.png]]").unwrap();
    s.run("vault.rebuildCache", &json!({})).unwrap();
    s.run("files.setConfirmDelete", &json!({"value": false})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.delete", json!({"path": "C.md"}));
    h.run();
    assert_eq!(h.state().question, Some(crate::dialogs::Question::DeleteAttachments(vec!["a.png".into()])));
    h.get_by_label("Also delete the attachments that only this note used?");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().question.is_none() && !dir.join("a.png").exists() && dir.join(".trash/a.png").exists());
    h.state_mut().run("file.delete", json!({"path": "D.md"}));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().question.is_none() && dir.join("b.png").exists(), "Escape keeps them");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Automatically update internal links is off (Obsidian 1.15.1's default): a rename asks
/// whether the links follow, with Update focused; Escape leaves them.
#[test]
fn a_rename_asks_whether_the_links_follow() {
    let (dir, s) = vault("asklinks");
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.rename", json!({"from": "A.md", "to": "N.md"}));
    h.run();
    assert_eq!(h.state().question, Some(crate::dialogs::Question::UpdateLinks { links: 1, notes: 1 }));
    h.get_by_label("Update 1 link to the new place?");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().question.is_none());
    assert_eq!(std::fs::read_to_string(dir.join("sub/B.md")).unwrap(), "see [[N]]\n");
    h.state_mut().run("file.rename", json!({"from": "N.md", "to": "O.md"}));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().question.is_none());
    assert_eq!(std::fs::read_to_string(dir.join("sub/B.md")).unwrap(), "see [[N]]\n", "Escape leaves them");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-11-03): the side panels' edges needed aiming. The pointer catches the
/// left panel's edge across 12 points.
#[test]
fn the_side_panels_edge_is_easy_to_catch() {
    let (dir, s) = vault("grab");
    let mut h = harness(s);
    h.run();
    let mut caught = Vec::new();
    for x in 150..450 {
        let at = egui::pos2(x as f32, 300.0);
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.step();
        if h.output().platform_output.cursor_icon == egui::CursorIcon::ResizeColumn {
            caught.push(x);
        }
    }
    assert!(caught.len() >= 11, "{caught:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-11-10): under XFCE (X11, no cursor theme installed as `default`) the
/// pointer kept its arrow over the side panels' edges. Without a theme X11 has only its core
/// cursors, and none of the names tried for egui's `ResizeHorizontal` (`ew-resize`,
/// `h_double_arrow`, `size_hor`) is one of them: a frame never leaves such a cursor to the
/// system, it asks for one that falls back on a core cursor.
#[test]
fn resize_cursors_have_a_core_x11_cursor_to_fall_back_on() {
    use egui::CursorIcon as C;
    for (asked, shown) in [
        (C::ResizeHorizontal, C::ResizeColumn),
        (C::ResizeVertical, C::ResizeRow),
        (C::ResizeNwSe, C::ResizeSouthEast),
        (C::ResizeNeSw, C::ResizeNorthEast),
        (C::ResizeEast, C::ResizeEast),
        (C::Text, C::Text),
    ] {
        assert_eq!(crate::look::portable_cursor(asked), shown, "{asked:?}");
    }
    let (dir, s) = vault("cursors");
    let mut h = harness(s);
    h.run();
    for x in 0..1200 {
        h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(x as f32, 300.0)));
        h.step();
        let icon = h.output().platform_output.cursor_icon;
        assert_eq!(crate::look::portable_cursor(icon), icon, "at x = {x}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-11-03): the formatting bar belongs to the note's frame, above it by
/// default (as in a word processor); Settings › Editor puts it under the note or hides it.
#[test]
fn the_formatting_bar_sits_in_the_notes_frame() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    let first_line =
        |h: &Harness<'static, App>| h.state().editor.lines.first().map(|l| l.screen_rect().top()).expect("a line");
    let bold = h.get_by_label("Bold").rect();
    assert!(bold.bottom() <= first_line(&h), "above the note");
    let tabs = h.get_all_by_label("New tab").next().expect("New Tab").rect();
    assert!(bold.top() >= tabs.bottom(), "under the tabs, in the pane");
    h.state_mut().run("appearance.setFormatBar", json!({"position": "bottom"}));
    h.run();
    let bold = h.get_by_label("Bold").rect();
    assert!(bold.top() >= first_line(&h), "under the note");
    let status = h.get_by_label("Live Preview").rect();
    assert!(bold.bottom() <= status.top());
    h.state_mut().run("appearance.setFormatBar", json!({"position": "hidden"}));
    h.run();
    assert!(h.query_by_label("Bold").is_none());
}

/// The status bar shows the shortcuts useful where the user is (owner's request,
/// 2026-11-03); a click on one runs it; the setting hides them.
#[test]
fn the_status_bar_teaches_the_shortcuts() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    let palette = format!("{} Commands", crate::bars::key_label("Mod+P"));
    h.get_by_label(&palette).click();
    h.run();
    assert!(h.state().palette.is_some(), "the hint ran its command");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().run("select.all", json!({}));
    h.run();
    h.get_by_label(&format!("{} Bold", crate::bars::key_label("Mod+B")));
    h.state_mut().run("appearance.toggleHints", json!({"value": false}));
    h.run();
    assert!(h.query_by_label(&format!("{} Bold", crate::bars::key_label("Mod+B"))).is_none());
}

/// Strict line breaks in Reading view (owner's request, 2026-11-03): a paragraph's second
/// line goes on after the first one's text, on its row; a click on its link follows it.
#[test]
fn strict_line_breaks_join_lines_in_reading_view() {
    let (dir, mut s) = vault("strict");
    std::fs::write(dir.join("A.md"), "one\ntwo [[B]]\n\nthree").unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let at = |h: &Harness<'static, App>, block, off| {
        let doc = &h.state().session.tab.doc;
        h.state().editor.point_of(doc, pyrite_engine::model::Pos::new(block, off)).expect("placed")
    };
    assert!(at(&h, 1, 0).y > at(&h, 0, 3).y + 4.0, "off: each line on its own row");
    h.state_mut().run("editor.setStrictLineBreaks", json!({"value": true}));
    h.run();
    let (end, next) = (at(&h, 0, 3), at(&h, 1, 0));
    assert!((next.y - end.y).abs() < 1.0 && next.x > end.x, "{end:?} {next:?}");
    assert!(at(&h, 3, 0).y > next.y + 4.0, "a blank line starts a paragraph");
    let link = at(&h, 1, 7) - egui::vec2(3.0, 0.0);
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: link,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        });
        if !pressed {
            // Gone: resting on B's own link, it would open its preview.
            h.input_mut().events.push(egui::Event::PointerGone);
        }
        h.run();
    }
    let path = h.state().session.tab.path.clone();
    assert!(path.as_ref().is_some_and(|p| p.ends_with("sub/B.md")), "{path:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Tables edited as tables in Live Preview (owner's request, 2026-11-03): the caret in a cell
/// keeps the table rendered; Tab goes to the next cell (a new row at the end), a typed `|`
/// is text in the cell; the status bar says so.
#[test]
fn tables_are_edited_as_tables() {
    let doc = pyrite_engine::model::Document::from_text("| A | B |\n| --- | --- |\n| 1 | 2 |").unwrap();
    let mut s = Session::new(doc);
    s.run("select.set", &json!({"anchor": {"block": 2, "off": 7}, "focus": {"block": 2, "off": 7}})).unwrap();
    let mut h = harness(s);
    h.run();
    assert!(h.state().editor.lines.iter().all(|l| l.block != 1), "the delimiter row stays hidden");
    h.get_by_label("Tab Next cell");
    h.key_press(Key::Tab);
    h.run();
    h.input_mut().events.push(egui::Event::Text("a|b".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "| A | B |\n| --- | --- |\n| 1 | 2 |\n| a\\|b |  |");
}

/// Backspace in a table cell stays in it (owner's bug, 2026-11-03: emptying a cell took its
/// pipe too, at the next press): at the cell's start nothing is deleted.
#[test]
fn backspace_in_a_cell_keeps_the_pipes() {
    let doc = pyrite_engine::model::Document::from_text("| A | B |\n| --- | --- |\n| 1 | 2 |").unwrap();
    let mut s = Session::new(doc);
    s.run("select.set", &json!({"anchor": {"block": 2, "off": 3}, "focus": {"block": 2, "off": 3}})).unwrap();
    let mut h = harness(s);
    h.run();
    for _ in 0..3 {
        h.key_press(Key::Backspace);
        h.run();
    }
    assert_eq!(h.state().session.tab.doc.block(2).unwrap().text, "|  | 2 |");
    h.input_mut().events.push(egui::Event::Text("x".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.block(2).unwrap().text, "| x | 2 |");
}

/// Insert Table asks for the size on a grid (owner's request, 2026-11-03): from the formatting
/// bar's button or the shortcut; the pointer or the arrows choose, a click or Enter inserts,
/// Escape gives up.
#[test]
fn a_table_is_inserted_from_a_grid() {
    let doc = pyrite_engine::model::Document::from_text("text").unwrap();
    let mut s = Session::new(doc);
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 4}, "focus": {"block": 0, "off": 4}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_label("Insert Table").click();
    h.run();
    assert!(h.state().table_picker.is_some(), "the button opens the grid");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().table_picker.is_none(), "Escape gives up");
    assert_eq!(h.state().session.tab.doc.plain_text(), "text");
    // The shortcut opens it at the caret; the arrows choose: 4 columns, a header and 1 row.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::T);
    h.run();
    assert!(h.state().table_picker.is_some(), "Mod+Alt+T opens the grid");
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowUp);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().table_picker.is_none());
    assert_eq!(
        h.state().session.tab.doc.plain_text(),
        "text\n| Column 1 | Column 2 | Column 3 | Column 4 |\n| --- | --- | --- | --- |\n|  |  |  |  |"
    );
    // A click on the grid inserts the size under the pointer.
    h.state_mut().run("select.set", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}}));
    h.state_mut().run("table.insert", json!({}));
    h.run();
    let grid = h.get_by_label("Table size").rect();
    let step = grid.width() / crate::table_picker::GRID as f32;
    let at = grid.min + egui::vec2(step * 1.5, step * 2.5);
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
    assert_eq!(h.state().session.tab.doc.block(1).unwrap().text, "| Column 1 | Column 2 |", "2 columns");
    assert_eq!(h.state().session.tab.doc.block(4).unwrap().text, "|  |  |", "a header and 2 rows");
}

/// A table's `+` (owner's request, 2026-11-03): under it a row, at its right a column; they
/// show while the pointer is over the table. A right click in a cell offers its rows and
/// columns.
#[test]
fn a_tables_plus_buttons_and_menu_add_rows_and_columns() {
    let doc = pyrite_engine::model::Document::from_text("intro\n| A | B |\n| --- | --- |\n| 1 | 2 |\nend").unwrap();
    let mut s = Session::new(doc);
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    assert!(h.query_by_label("Add row").is_none(), "hidden away from the table");
    let row = h.state().editor.lines.iter().find(|l| l.block == 3).map(|l| l.screen_rect()).expect("row");
    h.hover_at(row.center());
    h.run();
    h.get_by_label("Add column").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.block(1).unwrap().text, "| A | B |  |");
    h.hover_at(row.center());
    h.run();
    h.get_by_label("Add row").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.block(4).unwrap().text, "|  |  |  |");
    // The right click: the caret goes into the cell, the menu has the table's rows.
    let first = h.state().editor.lines.iter().find(|l| l.block == 3).map(|l| l.screen_rect()).expect("row");
    let p = egui::pos2(first.left() + 12.0, first.center().y);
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
    h.run();
    h.get_by_label("Column");
    h.get_by_label("Delete table");
    h.get_by_label("Row").hover();
    h.run();
    h.get_all_by_label("Move row down").last().expect("the menu row").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.block(3).unwrap().text, "|  |  |  |");
    assert_eq!(h.state().session.tab.doc.block(4).unwrap().text, "| 1 | 2 |  |");
}

/// Every border of a table shows (owner's bug, 2026-11-03: the columns had none): each row is
/// as wide as its columns, a border between each cell and the next, the row's own around.
#[test]
fn a_tables_columns_have_borders() {
    let doc = pyrite_engine::model::Document::from_text("intro\n| A | Bee |\n| --- | --- |\n| 1 | 2 |").unwrap();
    let mut s = Session::new(doc);
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    let (cells, frame) = h.state().editor.table_cells(3).expect("a rendered row");
    assert_eq!(cells.len(), 2);
    assert!((cells[0].right() - cells[1].left()).abs() < 0.5, "the cells meet at a column border");
    assert!(frame.right() < 600.0, "the row stops at its last column, not at the note's edge");
    assert!((frame.right() - cells[1].right()).abs() < 2.0);
    let (head, _) = h.state().editor.table_cells(1).expect("the header");
    assert_eq!(head.iter().map(|r| r.left()).collect::<Vec<_>>(), cells.iter().map(|r| r.left()).collect::<Vec<_>>());
    let td = h.state_mut().look.style(&[
        pyrite_engine::style::Node::new("editor"),
        pyrite_engine::style::Node::new("tr"),
        pyrite_engine::style::Node::new("td"),
    ]);
    assert!(td.border_width.right > 0.0, "the default theme draws the column borders");
}

/// #18: a tall inline formula (a matrix) makes its line taller, above and below its text, so
/// it doesn't run into the lines around it; a small one leaves its line as it is.
#[test]
fn a_tall_inline_formula_makes_room_for_itself() {
    let doc = pyrite_engine::model::Document::from_text(
        "plain\nA $\\begin{pmatrix} a \\\\ b \\\\ c \\end{pmatrix}$ b\nsmall $x^2$\nplain",
    )
    .unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let heights: Vec<f32> = h.state().editor.lines.iter().map(|l| l.rect().height()).collect();
    let [plain, tall, small, last] = heights[..] else { panic!("{heights:?}") };
    assert!(tall > 2.0 * plain, "{heights:?}");
    // (An exponent's line was already a little taller.)
    assert!(small - plain < 3.0 && (last - plain).abs() < 0.5, "{heights:?}");
}

/// Inline code sits on the line's baseline, in a box around its glyphs (owner's review,
/// 2026-11-04: its background ran under the line, its text lower than the rest).
#[test]
fn inline_code_sits_on_the_baseline_in_its_own_box() {
    let doc = pyrite_engine::model::Document::from_text("plain\nA list with `some code` and ==marked== words").unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let (boxes, baselines) = h.state().editor.inline_boxes_of(1);
    assert_eq!(boxes.len(), 2, "the code and the highlight");
    let line = h.state().editor.lines.iter().find(|l| l.block == 1).map(|l| l.rect()).unwrap();
    let first = baselines.first().copied().unwrap();
    assert!(baselines.iter().all(|b| (b - first).abs() < 0.5), "{baselines:?}");
    for b in &boxes {
        // Around the glyphs, inside the line: the row's leading is left out of it.
        assert!(b.top() >= line.top() + 2.0 && b.bottom() <= line.bottom(), "{b:?} in {line:?}");
        assert!(b.top() < first && b.bottom() > first, "{b:?} baseline {first}");
    }
}

/// A line's leading is shared above and below its text, as in CSS: a table's cell and a
/// callout's box hold their text in the middle (owner's review, 2026-11-04: egui put it all
/// under the text). The last line of a callout has room under it, as its title above it.
#[test]
fn text_sits_in_the_middle_of_its_line() {
    let doc = pyrite_engine::model::Document::from_text(
        "A paragraph\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n> [!note] Title\n> One\n> Two",
    )
    .unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    for block in [0, 2, 4, 6, 7, 8] {
        let (room, top, bottom) = h.state().editor.text_band_of(block).unwrap();
        let (above, below) = (top - room.top(), room.bottom() - bottom);
        assert!(above > 1.0 && (above - below).abs() <= 1.5, "line {block}: {above} above, {below} below");
    }
    let pad = |b: usize| h.state().editor.lines.iter().find(|l| l.block == b).unwrap().style().padding;
    assert!(pad(6).top > 0.0 && pad(6).bottom == 0.0 && pad(7).bottom == 0.0, "{:?} {:?}", pad(6), pad(7));
    assert_eq!(pad(8).bottom, pad(6).top, "the callout's last line");
}

/// A task's box and a callout's icon are centred on the text's capitals, not on the line's
/// height with its leading (owner's review, 2026-11-04: they sat low).
#[test]
fn boxes_and_icons_are_centred_on_the_text() {
    let doc = pyrite_engine::model::Document::from_text("- [ ] Task\n- [x] Done\n\n> [!note] Title\n> Body").unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let em = h.state().editor.lines[0].style().font_size;
    for block in [0, 1, 3] {
        let (marks, baseline) = h.state().editor.marks_of(block);
        let (mark, baseline) = (marks.first().copied().expect("a mark"), baseline.unwrap());
        let (_, top, _) = h.state().editor.text_band_of(block).unwrap();
        // Half a capital (0.36 em) above the baseline; the row's middle is lower.
        let want = baseline - 0.36 * em;
        assert!((mark.center().y - want).abs() < 1.0, "line {block}: {mark:?}, baseline {baseline}");
        assert!(mark.top() > top - 3.0 && mark.bottom() < baseline + 0.25 * em, "line {block}: {mark:?}");
    }
}

/// A list item's text starts where a task's does: the bullet is drawn in the room of a box,
/// its dot where the box's centre is (owner's review, 2026-11-04: 6px apart).
#[test]
fn bullets_and_tasks_line_up() {
    let doc = pyrite_engine::model::Document::from_text("- [ ] task\n- item\n- [x] done").unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let (ed, doc) = (&h.state().editor, &h.state().session.tab.doc);
    let starts = [ed.x_of(doc, 0, 6), ed.x_of(doc, 1, 2), ed.x_of(doc, 2, 6)].map(Option::unwrap);
    assert!(starts.iter().all(|x| (x - starts[0]).abs() < 0.5), "{starts:?}");
    let (boxes, _) = ed.marks_of(0);
    let dot = ed.bullets_of(1);
    assert_eq!(dot.len(), 1);
    assert!((dot[0].x - boxes[0].center().x).abs() < 0.5, "{dot:?} {boxes:?}");
}

/// A panel's snippet (a backlink, a search result) shows the line rendered: links by their
/// text, tags and emphasis styled, the Markdown syntax hidden; the hits (here the link to the
/// open note) on their background (owner's review, 2026-11-04: `[[Accueil]]` showed as typed).
#[test]
fn snippets_show_their_line_rendered() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    let text = "Back to [[Home]], see **this** #tag";
    let hit = egui::Color32::YELLOW;
    let job = crate::editor::snippet_job(&mut h.state_mut().look, text, 12.0, &[(8, 16)], hit);
    assert_eq!(job.text, "Back to Home, see this #tag");
    let lit: String = job
        .sections
        .iter()
        .filter(|s| s.format.background == hit)
        .filter_map(|s| job.text.get(s.byte_range.start.0..s.byte_range.end.0))
        .collect();
    assert_eq!(lit, "Home");
    assert!(job.sections.iter().all(|s| s.format.font_id.size == 12.0));
    let colours: std::collections::HashSet<_> = job.sections.iter().map(|s| s.format.color).collect();
    assert!(colours.len() > 1, "the link and the tag in their colour");
}

/// A canvas card's done task is struck through, not underlined: its text, scaled with the board,
/// keeps a line height to its size, so egui's strike (half the row's height) crosses the letters
/// (seen in the launch screenshots, 2026-12-14).
#[test]
fn a_card_strikes_its_done_task_through_the_letters() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    let job = crate::editor::markdown_job(&mut h.state_mut().look, "- [x] Done\n- [ ] Open", 400.0, 0.5);
    let struck: Vec<_> = job.sections.iter().filter(|s| s.format.strikethrough != egui::Stroke::NONE).collect();
    assert!(!struck.is_empty(), "the done task is struck");
    for s in &job.sections {
        let (size, height) = (s.format.font_id.size, s.format.line_height.unwrap_or(0.0));
        assert!(height < size * 2.5, "a line height to the scaled size: {size} {height}");
    }
}

/// #18: in Live Preview, a `$$` block being edited shows its formula under its last line, where
/// it will show once the caret leaves; not in Source mode, nor once the caret is elsewhere.
#[test]
fn an_edited_formula_is_previewed_under_its_source() {
    let doc = pyrite_engine::model::Document::from_text("Before.\n$$\n\\frac{a}{b}\n$$\nAfter.").unwrap();
    let mut s = Session::new(doc);
    s.run("select.set", &json!({"anchor": {"block": 2, "off": 1}, "focus": {"block": 2, "off": 1}})).unwrap();
    let mut h = harness(s);
    h.run();
    assert_eq!(h.state().editor.previewed(), vec![3]);
    // The line after the block comes under the preview, the height of a fraction lower.
    let gap = |h: &Harness<'static, App>| {
        let rect = |b: usize| h.state().editor.lines.iter().find(|l| l.block == b).map(|l| l.rect()).unwrap();
        rect(4).top() - rect(3).bottom()
    };
    let (font, previewed) = (h.state().editor.lines[0].rect().height(), gap(&h));
    assert!(previewed > 1.5 * font, "{previewed} {font}");
    h.state_mut().session.run("workspace.setViewMode", &json!({"mode": "source"})).unwrap();
    h.run();
    assert_eq!(h.state().editor.previewed(), Vec::<usize>::new());
    assert!(gap(&h) < font, "{}", gap(&h));
    h.state_mut().session.run("workspace.setViewMode", &json!({"mode": "livePreview"})).unwrap();
    h.state_mut()
        .session
        .run("select.set", &json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}}))
        .unwrap();
    h.run();
    assert_eq!(h.state().editor.previewed(), Vec::<usize>::new());
}

/// #5: Settings › Appearance has a theme for each scheme; choosing the dark one's sets the
/// dark scheme's theme only.
#[test]
fn the_settings_choose_a_theme_for_each_scheme() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run();
    h.get_by_label("Appearance").click();
    h.run();
    assert!(h.query_by_label("Light theme").is_some() && h.query_by_label("Dark theme").is_some());
    // The dark theme's choice (the light one's comes first), then a dark theme.
    h.get_all_by_value("Pyrite (default)").nth(1).unwrap().click();
    h.run();
    assert!(h.query_by_label("Nocturne").is_some() && h.query_by_label("Ember").is_some());
    h.get_by_label("Nocturne").click();
    h.run();
    let a = &h.state().session.appearance;
    assert_eq!(a.themes.dark.as_ref().map(|t| t.name.as_str()), Some("nocturne"));
    assert!(a.themes.light.is_none());
    assert_eq!(a.scheme(), pyrite_engine::style::Scheme::Dark, "a dark theme shows at once");
}

/// #5: "Adapt to system" follows the system's light or dark, as the window hears it, and egui's
/// own widgets follow the theme.
#[test]
fn the_scheme_follows_the_system() {
    let mut s = Session::new(sample_document());
    s.run("appearance.setScheme", &json!({"scheme": "system"})).unwrap();
    let mut h = harness(s);
    h.input_mut().system_theme = Some(egui::Theme::Dark);
    h.run();
    assert_eq!(h.state().session.appearance.scheme(), pyrite_engine::style::Scheme::Dark);
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);
    h.input_mut().system_theme = Some(egui::Theme::Light);
    h.run();
    assert_eq!(h.state().session.appearance.scheme(), pyrite_engine::style::Scheme::Light);
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    // A fixed scheme stays as it is.
    h.state_mut().session.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
    h.input_mut().system_theme = Some(egui::Theme::Light);
    h.run();
    assert_eq!(h.state().session.appearance.scheme(), pyrite_engine::style::Scheme::Dark);
}

/// #5: the window paints a serif text font in a serif (Libertinus Serif, bundled), and
/// `sans-serif` stays sans.
#[test]
fn a_serif_text_font_is_painted_in_serif() {
    let mut s = Session::new(sample_document());
    let family = |s: &Session, path: &str| {
        let st = s.appearance.inspect(path).unwrap();
        crate::look::family(&st, true)
    };
    let named = |n: &str| egui::FontFamily::Name(n.into());
    assert_eq!(family(&s, "editor > p"), named("sans"));
    s.run("appearance.setFont", &json!({"role": "text", "family": "Libertinus Serif"})).unwrap();
    assert_eq!(family(&s, "editor > p"), named("serif"));
    assert_eq!(family(&s, "editor > p > strong"), named("serif-bold"));
    assert_eq!(family(&s, "editor > p > em"), named("serif-italic"));
    // The interface keeps its own font.
    assert_eq!(family(&s, "statusbar"), named("sans"));
    // A serif theme font without a bundled name still finds the serif.
    s.run("appearance.setTheme", &json!({"css": ":root { --font-text: Georgia, serif }"})).unwrap();
    s.run("appearance.setFont", &json!({"role": "text"})).unwrap();
    assert_eq!(family(&s, "editor > p"), named("serif"));
}

/// Settings › Appearance lists each role's fonts in the order tried (#35, M29, as Obsidian's):
/// "+ Add font…" offers the families by name, a pick goes last in the list; none listed, the
/// theme's own is said.
#[test]
fn the_fonts_are_ordered_lists() {
    use pyrite_engine::appearance::FontRole;
    // The system's fonts' names are drawn by a thread, each a repaint: steps, not runs.
    let mut h = Harness::builder().with_size(egui::vec2(900.0, 600.0)).with_max_steps(64).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(Session::new(sample_document())),
    );
    let at = crate::settings::Dialog::at(&h.state().session, "textFont");
    h.state_mut().settings = Some(at);
    h.run();
    assert_eq!(h.get_all_by_label("Theme default").count(), 3, "three roles, none listed");
    let add = |h: &mut Harness<'static, App>, family: &str| {
        // The text font's: the second list.
        h.get_all_by_label("+ Add font…").nth(1).unwrap().scroll_to_me();
        h.run();
        h.get_all_by_label("+ Add font…").nth(1).unwrap().click();
        h.run();
        h.event(egui::Event::Text(family.to_string()));
        h.run();
        h.get_by_label(family).scroll_to_me();
        h.run();
        h.get_by_label(family).click();
        h.run();
    };
    add(&mut h, "Libertinus Serif");
    add(&mut h, "Liberation Mono");
    let fonts = |h: &Harness<'static, App>| h.state().session.appearance.settings.fonts(FontRole::Text).to_vec();
    assert_eq!(fonts(&h), ["Libertinus Serif", "Liberation Mono"]);
    assert_eq!(h.get_all_by_label("Theme default").count(), 2);
    // The second moved up: first.
    h.get_all_by_label("Move up").last().unwrap().scroll_to_me();
    h.run();
    h.get_all_by_label("Move up").last().unwrap().click();
    h.run();
    assert_eq!(fonts(&h), ["Liberation Mono", "Libertinus Serif"]);
}

/// Settings › CSS snippets lists the files of the folder; a switch turns one on, which the
/// theme shows, and off.
#[test]
fn the_settings_list_the_snippets_with_a_switch_each() {
    let (dir, s) = vault("snippets");
    let folder = dir.join(".pyrite/snippets");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("wide.css"), "editor { max-width: none }").unwrap();
    let mut h = harness(s);
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_all_by_label("CSS snippets").next().unwrap().click();
    h.run();
    h.get_by_label("Reload CSS Snippets");
    h.get_all_by_label("wide").next().unwrap().click();
    h.run();
    assert_eq!(h.state().session.appearance.snippet_list(), vec![("wide".to_string(), true)]);
    h.get_all_by_label("wide").next().unwrap().click();
    h.run();
    assert_eq!(h.state().session.appearance.snippet_list(), vec![("wide".to_string(), false)]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Search the Settings opens them on their search field: the settings of every section that
/// match show, under their section's name, and work there; a section clicked ends the search.
#[test]
fn the_settings_are_searched_in_their_window() {
    let (dir, s) = vault("settings-search");
    let mut h = harness(s);
    h.state_mut().run("workspace.searchSettings", json!({}));
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).next().unwrap().type_text("merging");
    h.run();
    h.get_by_label("Text position when merging");
    assert!(h.query_by_label("Reopen tabs at startup").is_none());
    h.state_mut().run("workspace.searchSettings", json!({"query": "startup"}));
    h.run();
    h.get_all_by_label("Reopen tabs at startup").next().unwrap().click();
    h.run();
    assert!(!h.state().session.options.restore_tabs);
    h.get_all_by_label("Editor").next().unwrap().click();
    h.run();
    assert!(h.query_by_label("Reopen tabs at startup").is_none());
    h.get_by_label("Default view");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a phone (owner's bug, 2026-12-15), typing in the settings' search field keeps the field
/// and the keyboard: the settings that match show, in whichever section they are, and the
/// others don't; clearing the field brings the list of sections back.
#[test]
fn on_a_phone_the_settings_search_filters_in_place() {
    let (dir, mut s) = vault("settings-search-phone");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(412.0, 900.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    // The settings' field, under the window's title (the note's title is another field).
    h.get_all_by_role(egui::accesskit::Role::TextInput).find(|n| n.rect().top() < 70.0).unwrap().click();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).find(|n| n.rect().top() < 70.0).unwrap().type_text("vim");
    h.run();
    assert!(h.ctx.egui_wants_keyboard_input(), "the field keeps its focus");
    assert!(h.output().platform_output.ime.is_some(), "the keyboard stays up");
    h.get_by_label("Keymap");
    assert!(h.query_by_label("Reopen tabs at startup").is_none(), "an unrelated setting is not shown");
    for _ in 0..3 {
        h.key_press(Key::Backspace);
        h.run();
    }
    assert!(h.query_by_label("Keymap").is_none(), "cleared: the list of sections is back");
    h.get_by_label("Editor");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings › File recovery › Clear history (#35, M33): the first click only arms the button,
/// which says so; the second clears the vault's snapshots.
#[test]
fn clear_history_asks_for_a_second_click() {
    let (dir, mut s) = vault("settings-clear-history");
    s.snapshots = Some(dir.join(".cache/recovery"));
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("recovery.snapshot", &json!({})).unwrap();
    let count = |h: &Harness<'static, App>| pyrite_engine::recovery::list(&h.state().session, &dir.join("A.md")).len();
    let mut h = harness(s);
    h.state_mut().run("workspace.searchSettings", json!({"query": "clear history"}));
    h.run();
    h.get_by_label("Clear").click();
    h.run();
    assert_eq!(count(&h), 1, "one click: nothing cleared yet");
    h.get_by_label("Click again to clear").click();
    h.run();
    assert_eq!(count(&h), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Note composer's Confirm file merge (#35, M34), on as in Obsidian: the window asks first;
/// Cancel keeps both notes, Merge merges.
#[test]
fn a_merge_is_confirmed_first() {
    let (dir, mut s) = vault("confirm-merge");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.merge", json!({"path": "sub/B.md"}));
    h.run();
    h.get_by_label("Merge “A” into “B”?");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(dir.join("A.md").exists() && h.query_by_label("Merge “A” into “B”?").is_none());
    h.state_mut().run("file.merge", json!({"path": "sub/B.md"}));
    h.run();
    h.get_by_label("Merge").click();
    h.run();
    assert!(!dir.join("A.md").exists());
    assert!(std::fs::read_to_string(dir.join("sub/B.md")).unwrap().contains("alpha"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An error in the status bar goes by itself after ten seconds (as a toast), and a message set
/// again later shows again for its own ten seconds.
#[test]
fn an_error_in_the_status_bar_goes_after_ten_seconds() {
    let (dir, s) = vault("status-time");
    let mut h = harness(s);
    h.input_mut().time = Some(10.0);
    h.run();
    h.state_mut().run("file.open", json!({"path": "Missing.md"}));
    h.run();
    let shown = |h: &Harness<'_, App>| h.state().status_parts().iter().any(|p| p.contains("Missing.md"));
    assert!(shown(&h), "the error shows: {:?}", h.state().status_parts());
    h.input_mut().time = Some(19.0);
    h.run();
    assert!(shown(&h), "still shown before ten seconds");
    h.input_mut().time = Some(20.5);
    h.run();
    assert!(!shown(&h), "gone after ten seconds: {:?}", h.state().status_parts());
    assert!(h.state().session.status.is_empty());
    h.state_mut().run("file.open", json!({"path": "Missing.md"}));
    h.input_mut().time = Some(25.0);
    h.run();
    assert!(shown(&h), "the same error set again shows again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings › General › Slow startup alert (#35, M38), off as in Obsidian: on, a start longer
/// than 3 s says how long in the status bar; a quick one says nothing.
#[test]
fn a_slow_start_is_told_when_asked() {
    let mut h = harness(no_properties());
    h.run();
    h.state_mut().session.status.clear();
    h.state_mut().startup_alert(Some(4.25));
    assert!(h.state().session.status.is_empty(), "off at first");
    h.state_mut().session.run("app.setSlowStartupAlert", &json!({"value": true})).unwrap();
    h.state_mut().startup_alert(Some(1.0));
    assert!(h.state().session.status.is_empty(), "quick: nothing");
    h.state_mut().startup_alert(Some(4.25));
    assert_eq!(h.state().session.status, "Pyrite took 4.2 s to start");
}

/// Settings › Hotkeys' filters, as Obsidian's (#35, M31): chips for the commands with a key,
/// with one the user chose, without one; ⌨ then a key shows the commands that key runs.
#[test]
fn the_hotkeys_are_filtered_by_their_keys() {
    let mut h = harness(no_properties());
    h.state_mut().session.run("hotkeys.set", &json!({"command": "recovery.list", "key": "Mod+Alt+Shift+9"})).unwrap();
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_all_by_label("Hotkeys").next().unwrap().click();
    h.run();
    let shows = |h: &Harness<'static, App>, label: &str| h.query_all_by_label(label).next().is_some();
    // (Only the rows in view are drawn, and the two are far down the whole list: they are
    // looked for in the lists filtered.)
    h.get_by_label("Assigned by me").click();
    h.run();
    assert!(shows(&h, "Open Local History") && !shows(&h, "Find in File"));
    h.get_by_label("Unassigned").click();
    h.run();
    assert!(!shows(&h, "Find in File") && !shows(&h, "Open Local History"));
    h.get_by_label("All").click();
    h.run();
    // By key: Mod+F runs Find in File.
    h.get_by_label("⌨").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    assert!(shows(&h, "Find in File") && !shows(&h, "Open Local History"), "only what the key runs");
    assert!(h.state().settings.is_some(), "the key didn't close or run anything");
    h.get_by_label("⌨").click();
    h.run();
    h.get_by_label("Assigned by me").click();
    h.run();
    assert!(shows(&h, "Open Local History"), "the key no longer filters");
}

/// Settings › Hotkeys: a click on a command's key, then the keys: they run it, the menus and
/// the palette name them. Escape stops listening without closing the window; a key another
/// command has is given only after asking.
#[test]
fn a_hotkey_is_chosen_in_the_settings() {
    let mut h = harness(no_properties());
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_all_by_label("Hotkeys").next().unwrap().click();
    h.run();
    // The hotkeys' filter (the settings' search field comes first).
    let field = h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap();
    field.focus();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("bold");
    h.run();

    // Listening, then Escape: the window stays.
    let key = crate::bars::key_label("Mod+B");
    h.get_by_label(&key).click();
    h.run();
    h.get_by_label("Press the keys… Esc to cancel");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().settings.is_some());
    h.get_by_label(&key);

    // A key of its own.
    h.get_by_label(&key).click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::K);
    h.run();
    assert_eq!(h.state().session.by_shortcut("Mod+Alt+K").map(|c| c.id), Some("format.bold"));
    h.get_by_label(&crate::bars::key_label("Mod+Alt+K"));

    // A key that is taken: nothing changes until asked.
    h.get_by_label(&crate::bars::key_label("Mod+Alt+K")).click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::I);
    h.run();
    h.get_by_label("Already used by Italic");
    assert_eq!(h.state().session.by_shortcut("Mod+I").map(|c| c.id), Some("format.italic"));
    h.get_by_label("Reassign").click();
    h.run();
    assert_eq!(h.state().session.by_shortcut("Mod+I").map(|c| c.id), Some("format.bold"));

    // Reset gives the default key back.
    h.get_by_label("Reset").click();
    h.run();
    assert_eq!(h.state().session.by_shortcut("Mod+B").map(|c| c.id), Some("format.bold"));

    // `+`: a key more, the command's own kept (Bold's row comes first).
    h.get_all_by_label("+").next().unwrap().click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::J);
    h.run();
    let s = &h.state().session;
    assert_eq!(s.by_shortcut("Mod+Alt+J").map(|c| c.id), Some("format.bold"));
    assert_eq!(s.by_shortcut("Mod+B").map(|c| c.id), Some("format.bold"));
    h.get_by_label(&crate::bars::key_label("Mod+Alt+J"));
}

/// A key on a command that needs parameters asks for them, as the palette does.
#[test]
fn a_hotkey_on_a_command_with_parameters_asks_for_them() {
    let mut s = Session::new(sample_document());
    s.run("hotkeys.set", &json!({"command": "diagram.insert", "key": "Mod+Alt+D"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::D);
    h.run();
    assert!(h.state().palette.as_ref().is_some_and(|p| p.params.is_some()));
}

/// The sample note without its property: on top of the note, its field would be one more
/// text input to tell from the one a test looks for.
fn no_properties() -> Session {
    let mut s = Session::new(sample_document());
    s.tab.doc.frontmatter.clear();
    s
}

fn note_with_properties(name: &str, body: &str) -> (std::path::PathBuf, Session) {
    let dir = temp_root().join(format!("pyrite-ui-props-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), format!("---\n{body}\n---\n# Title\nbody\n")).unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    (dir, s)
}

/// The properties' heading folds them: a click leaves the heading only, another brings them back.
#[test]
fn the_properties_heading_folds_them() {
    let (dir, mut s) = note_with_properties("fold", "done: false");
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    let field = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "done").rect();
    // The heading just above the first property (the side panel may have its own "Properties").
    let heading = |h: &Harness<'static, App>| {
        h.get_all_by_label("Properties")
            .map(|n| n.rect())
            .filter(|r| r.bottom() <= field.top() + 1.0)
            .min_by(|a, b| (field.top() - a.bottom()).total_cmp(&(field.top() - b.bottom())))
            .expect("the heading")
    };
    let at = heading(&h).center();
    click(&mut h, at);
    h.run();
    assert!(h.state().session.tab.props_folded);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::CheckBox, "done").is_none());
    let at = heading(&h).center();
    click(&mut h, at);
    h.run();
    assert!(h.query_by_role_and_label(egui::accesskit::Role::CheckBox, "done").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A right click on a property's ×: it goes from every note that has it.
#[test]
fn a_property_is_removed_from_every_note() {
    let (dir, mut s) = note_with_properties("everywhere", "done: false");
    std::fs::write(dir.join("B.md"), "---\ndone: true\n---\nB").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    let field = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "done").rect();
    let x = h
        .get_all_by_label("×")
        .map(|n| n.rect())
        .find(|r| (r.center().y - field.center().y).abs() < field.height())
        .expect("the property's ×");
    h.hover_at(x.center());
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: x.center(),
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run();
    h.get_by_label("Remove from All 2 Notes").click();
    h.run();
    assert!(!h.state().session.tab.doc.frontmatter.contains_key("done"));
    assert!(!std::fs::read_to_string(dir.join("B.md")).unwrap().contains("done"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// On top of the note each property has the field of its type, and each change is a command.
#[test]
fn a_notes_properties_show_on_top_with_the_field_of_their_type() {
    let (dir, mut s) = note_with_properties("note", "done: false\ntags: [one, two]\ndue: 2026-11-05\nlink: \"[[B]]\"");
    std::fs::write(dir.join("B.md"), "text").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();

    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "done").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.property("done").as_deref(), Some("true"));

    h.get_by_label("× one").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.property("tags").as_deref(), Some("two"));

    // The calendar writes a day of the month shown, in the date's own format.
    h.get_by_label("Open calendar").click();
    h.run();
    h.get_by_label("21").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.property("due").as_deref(), Some("2026-11-21"));
    assert!(h.query_by_label("21").is_none(), "the calendar closed");

    // The type's menu sets it for the vault; the value that no longer fits warns.
    h.get_by_label("Date: due").click();
    h.run();
    h.get_by_label("Text").click();
    h.run();
    let types = &h.state().session.property_types;
    assert_eq!(types.get("due"), Some(&pyrite_engine::properties::PropType::Text));

    // A value that is a link opens its note.
    h.get_by_label("Open link").click();
    h.run();
    assert_eq!(h.state().session.tab.path.as_deref().and_then(|p| p.file_name()?.to_str()), Some("B.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The setting hides them, or shows the YAML, which Source mode always does.
#[test]
fn a_notes_properties_can_be_hidden_or_shown_as_yaml() {
    let (dir, s) = note_with_properties("display", "status: draft");
    let mut h = harness(s);
    h.run();
    assert!(h.query_by_label("status").is_some());

    h.state_mut().session.run("props.setDisplay", &json!({"mode": "hidden"})).unwrap();
    h.run();
    assert!(h.query_by_label("status").is_none());

    h.state_mut().session.run("props.setDisplay", &json!({"mode": "source"})).unwrap();
    h.run();
    assert_eq!(h.get_by_role(egui::accesskit::Role::MultilineTextInput).value().as_deref(), Some("status: draft"));
    h.get_by_role(egui::accesskit::Role::MultilineTextInput).focus();
    h.run();
    h.get_by_role(egui::accesskit::Role::MultilineTextInput).type_text("\nmore: 1");
    h.run();
    h.get_by_label("Show File Properties").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.property("more").as_deref(), Some("1"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A vault with these notes open in tabs of one pane.
fn open_tabs(name: &str, notes: &[&str]) -> (std::path::PathBuf, Session) {
    let dir = temp_root().join(format!("pyrite-ui-tabs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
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

fn press_and_drag<S: 'static>(h: &mut Harness<'_, S>, from: egui::Pos2, to: egui::Pos2) {
    let button = |pressed, pos| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(button(true, from));
    h.step();
    for i in 1..=4 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
        h.step();
    }
    h.event(button(false, to));
    h.run();
}

/// A tab dragged over a pane's right edge makes a pane there; dragged onto another pane's bar, it
/// joins its tabs; the pane it left closes.
#[test]
fn a_tab_is_dragged_to_a_new_pane_and_back() {
    let (dir, s) = open_tabs("drag", &["DragA", "DragB"]);
    let mut h = harness(s);
    h.run();
    let from = top_most(&h, "DragA").rect().center();
    let body = h.state().drops.bodies[0].1;
    press_and_drag(&mut h, from, egui::pos2(body.right() - 20.0, body.center().y));
    let panes: Vec<usize> = h.state().session.panes().panes().iter().map(|p| p.tabs.len()).collect();
    assert_eq!(panes, [1, 1], "a new pane on the right");
    let on_right = h.state().session.panes().panes()[1].tabs[0];
    assert_eq!(h.state().session.tab_id(), on_right, "the dragged tab, active");

    let from = top_most(&h, "DragB").rect().center();
    let to = top_most(&h, "DragA").rect().center();
    press_and_drag(&mut h, from, to);
    assert_eq!(h.state().session.panes().pane_count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The tab's menu pins and stacks; a stack shows a strip for each tab, a click on one shows it.
#[test]
fn tabs_are_pinned_and_stacked_from_their_menu() {
    let (dir, s) = open_tabs("stack", &["StackA", "StackB", "StackC"]);
    let mut h = harness(s);
    h.run();
    top_most(&h, "StackC").click_secondary();
    h.run();
    h.get_by_label("Pin").click();
    h.run();
    assert!(h.state().session.tabs()[2].pinned);
    assert!(h.query_by_label("Close StackC").is_none());
    h.get_by_label("Unpin StackC").click();
    h.run();
    assert!(!h.state().session.tabs()[2].pinned);

    top_most(&h, "StackC").click_secondary();
    h.run();
    h.get_by_label("Stack tabs").click();
    h.run();
    assert!(h.state().session.panes().panes()[0].stacked);
    assert!(h.query_by_label("Close StackC").is_none(), "no tab bar");
    top_most(&h, "StackA").click();
    h.run();
    assert_eq!(h.state().session.active_tab(), 0);
    top_most(&h, "StackB").click_secondary();
    h.run();
    h.get_by_label("Unstack tabs").click();
    h.run();
    assert!(!h.state().session.panes().panes()[0].stacked);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Where a dragged tab lands: between the tabs of a bar, in the middle of a pane, or on its side
/// near an edge.
#[test]
fn a_dragged_tab_lands_by_where_it_is() {
    use egui::{Rect, pos2};
    use tabs::{DropAt, Drops};
    let tab = |x: f32| Rect::from_min_size(pos2(x, 0.0), egui::vec2(100.0, 30.0));
    let bar = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(500.0, 30.0));
    let body = Rect::from_min_size(pos2(0.0, 30.0), egui::vec2(500.0, 400.0));
    let drops = Drops { bars: vec![(1, bar, vec![tab(0.0), tab(100.0)])], bodies: vec![(1, body)], ..Drops::default() };
    let at = |x, y| drops.target(pos2(x, y)).map(|t| t.0);
    assert_eq!(at(20.0, 10.0), Some(DropAt::Into(1, Some(0))));
    assert_eq!(at(70.0, 10.0), Some(DropAt::Into(1, Some(1))));
    assert_eq!(at(400.0, 10.0), Some(DropAt::Into(1, Some(2))));
    assert_eq!(at(250.0, 230.0), Some(DropAt::Into(1, None)));
    assert_eq!(at(10.0, 230.0), Some(DropAt::Beside(1, "left")));
    assert_eq!(at(490.0, 230.0), Some(DropAt::Beside(1, "right")));
    assert_eq!(at(250.0, 40.0), Some(DropAt::Beside(1, "up")));
    assert_eq!(at(250.0, 420.0), Some(DropAt::Beside(1, "down")));
    assert_eq!(at(600.0, 230.0), None);
}

/// A vault with a link to a longer note, its link rendered, in `mode`.
fn preview_vault(name: &str, mode: pyrite_engine::render::Mode) -> (std::path::PathBuf, Harness<'static, App>) {
    let (dir, mut s) = vault(name);
    std::fs::write(dir.join("Far.md"), "# Far\nthe preview shows this\n").unwrap();
    std::fs::write(dir.join("Here.md"), "go to [[Far]] now\nsecond line\n").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "Here.md"})).unwrap();
    s.appearance.mode = mode;
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    (dir, h)
}

/// Rest on the link of the note for longer than the preview waits (a step is 0.1 s here).
fn rest_on_link(h: &mut Harness<'static, App>) {
    let at = pyrite_engine::model::Pos::new(0, 8);
    let p = h.state().editor.point_of(&h.state().session.tab.doc, at).expect("the link is shown");
    h.hover_at(p + egui::vec2(3.0, 0.0));
    for _ in 0..6 {
        h.step();
    }
}

/// Reading view: resting on a link shows its note in a popover, without opening it; a click in
/// it opens the note; going away closes it.
#[test]
fn resting_on_a_link_previews_its_note() {
    let (dir, mut h) = preview_vault("preview-read", pyrite_engine::render::Mode::Reading);
    assert!(h.state().preview.shown().is_none());
    rest_on_link(&mut h);
    let (target, r) = h.state().preview.shown().map(|(t, r)| (t.to_string(), r)).expect("it opened");
    assert_eq!(target, "Far");
    let name = |h: &Harness<'static, App>| {
        h.state().session.tab.path.as_deref().and_then(|p| p.file_name()?.to_str()).map(String::from)
    };
    assert_eq!(name(&h).as_deref(), Some("Here.md"), "nothing opened");

    // The pointer goes to it: it stays. Away: it leaves.
    h.hover_at(r.center());
    for _ in 0..8 {
        h.step();
    }
    assert!(h.state().preview.shown().is_some());
    h.hover_at(egui::pos2(880.0, 590.0));
    for _ in 0..8 {
        h.step();
    }
    assert!(h.state().preview.shown().is_none(), "it left");

    rest_on_link(&mut h);
    let r = h.state().preview.shown().map(|(_, r)| r).expect("it opened again");
    click(&mut h, r.center());
    h.run();
    assert_eq!(name(&h).as_deref(), Some("Far.md"), "the click opened it");
    let _ = std::fs::remove_dir_all(&dir);
}

/// While writing, a link only shows its note with Mod held.
#[test]
fn a_link_in_a_note_being_edited_previews_with_mod() {
    let (dir, mut h) = preview_vault("preview-edit", pyrite_engine::render::Mode::LivePreview);
    rest_on_link(&mut h);
    assert!(h.state().preview.shown().is_none(), "not without Mod");
    h.event(egui::Event::ModifiersChanged(Modifiers::COMMAND));
    for _ in 0..6 {
        h.step();
    }
    assert!(h.state().preview.shown().is_some(), "with Mod");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings › Page preview (#35, M17), as Obsidian's: per source, Mod is needed or not; the
/// editor set free, resting on a link there shows it; Reading view set to need it, it waits.
#[test]
fn page_preview_needs_mod_where_the_settings_say() {
    let (dir, mut h) = preview_vault("preview-settings", pyrite_engine::render::Mode::LivePreview);
    h.state_mut().session.run("link.setPreviewModifier", &json!({"source": "editor", "value": false})).unwrap();
    rest_on_link(&mut h);
    assert!(h.state().preview.shown().is_some(), "the editor, free");
    let _ = std::fs::remove_dir_all(&dir);
    let (dir, mut h) = preview_vault("preview-settings-read", pyrite_engine::render::Mode::Reading);
    h.state_mut().session.run("link.setPreviewModifier", &json!({"source": "reading"})).unwrap();
    assert!(pyrite_engine::cmd::preview::needs_mod(&h.state().session, "reading"));
    rest_on_link(&mut h);
    assert!(h.state().preview.shown().is_none(), "Reading view now waits for Mod");
    assert!(h.state_mut().session.run("link.setPreviewModifier", &json!({"source": "nowhere"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The palette's Preview Link: the link under the caret, until Escape.
#[test]
fn preview_link_shows_the_link_under_the_caret_until_escape() {
    let (dir, mut h) = preview_vault("preview-key", pyrite_engine::render::Mode::LivePreview);
    let caret = json!({"anchor": {"block": 0, "off": 8}, "focus": {"block": 0, "off": 8}});
    h.state_mut().run("select.set", caret);
    h.state_mut().run("link.preview", json!({}));
    h.run();
    assert!(h.state().preview.shown().is_some());
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.state().preview.shown().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The bookmarks pane shows a group, folds it, and asks for its title when it is new.
#[test]
fn bookmark_groups_show_and_fold() {
    let (dir, mut s) = vault("bookmarks");
    s.run("bookmark.addGroup", &json!({"title": "Work"})).unwrap();
    s.run("bookmark.toggleFile", &json!({"path": "A.md"})).unwrap();
    s.run("bookmark.move", &json!({"from": 1, "to": 0, "place": "into"})).unwrap();
    s.run("workspace.showBookmarks", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    assert!(h.query_by_label("A").is_some());
    h.get_by_label("Work").click();
    h.run();
    assert!(h.query_by_label("A").is_none(), "folded");
    h.get_by_label("Work").click();
    h.run();
    assert!(h.query_by_label("A").is_some(), "unfolded");
    h.get_by_label("New Bookmark Group").click();
    h.run();
    assert!(h.query_by_label("Title").is_some(), "the form asks for its title");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Alt+Up moves the caret's line, in the window too (the caret's keys let it through).
#[test]
fn alt_up_moves_the_line() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("one\ntwo").unwrap());
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 1}, "focus": {"block": 1, "off": 1}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowUp);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "two\none");
}

/// A note open with the caret at its end, to type in.
fn typing_in(text: &str) -> Harness<'static, App> {
    let mut s = Session::new(pyrite_engine::model::Document::from_text(text).unwrap());
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h
}

/// `/` lists the commands that change the note, what follows narrows them, Enter removes what
/// was typed and runs the one chosen; one undo gives the command back, another the text. A
/// command with parameters asks for them.
#[test]
fn slash_commands_run_from_the_note() {
    let mut h = typing_in("word ");
    h.event(egui::Event::Text("/".into()));
    h.run();
    assert!(h.state().suggest.is_open());
    let ids: Vec<String> = h.state().suggest.items.iter().map(|i| i.link.clone()).collect();
    assert!(!ids.iter().any(|id| id.starts_with("text.") || id.starts_with("edit.")), "{ids:?}");
    h.event(egui::Event::Text("code bl".into()));
    h.run();
    assert_eq!(h.state().suggest.items.first().map(|i| i.link.as_str()), Some("format.codeBlock"));
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().suggest.is_open());
    let text = h.state().session.tab.doc.plain_text();
    assert!(text.contains("```") && !text.contains('/'), "{text:?}");
    h.state_mut().run("edit.undo", json!({}));
    h.state_mut().run("edit.undo", json!({}));
    assert_eq!(h.state().session.tab.doc.plain_text(), "word /code bl");

    let mut h = typing_in("");
    h.event(egui::Event::Text("/insert wikilink".into()));
    h.run();
    assert_eq!(h.state().suggest.items.first().map(|i| i.link.as_str()), Some("link.insertWikilink"));
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().suggest.is_open(), "Escape closes it");
    h.event(egui::Event::Text(" x".into()));
    h.run();
    assert!(!h.state().suggest.is_open(), "and it stays closed for this slash");
}

/// Not after a letter (a path, a date), not in code, not for a query that starts with a space.
#[test]
fn a_slash_lists_nothing_in_code_or_after_a_letter() {
    for (text, typed) in [("and", "/or"), ("```\ncode ", "/b"), ("", "/ b")] {
        let mut h = typing_in(text);
        h.event(egui::Event::Text(typed.into()));
        h.run();
        assert!(!h.state().suggest.is_open(), "{text:?} {typed:?}");
    }
}

/// Alt+click adds a cursor, typing goes to both, Escape keeps the main one, the last placed.
#[test]
fn alt_click_adds_a_cursor_and_escape_clears_them() {
    let mut h = typing_in("first\nsecond");
    let doc = h.state().session.tab.doc.clone();
    let p = h.state().editor.point_of(&doc, pyrite_engine::model::Pos::new(0, 5)).expect("the line is shown");
    h.hover_at(p);
    h.run();
    h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::ALT,
        });
    }
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    assert_eq!(h.state().session.tab.others.len(), 1, "{:?}", h.state().session.tab.sel);
    h.event(egui::Event::Text("!".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "first!\nsecond!");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().session.tab.others.is_empty());
    h.event(egui::Event::Text("?".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "first!?\nsecond!", "the last placed is the main one");
}

/// Shift+Up and Shift+Down extend every cursor's selection, a source line each; Up and Down
/// leave one cursor, the last placed, and move it (owner's bug of 2026-11-13; the last placed
/// since 2026-12-14); with the setting on, they move every cursor.
#[test]
fn up_and_down_leave_one_cursor_and_shift_extends_each() {
    let mut h = typing_in("ab\ncd\nef");
    h.state_mut().run("select.addCursorAbove", json!({}));
    h.run();
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    h.run();
    let s = &h.state().session.tab;
    assert!(s.others.len() == 1 && !s.sel.is_collapsed() && !s.others.iter().any(|c| c.is_collapsed()));
    let mut h = typing_in("ab\ncd\nef");
    h.state_mut().run("select.addCursorAbove", json!({}));
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    h.event(egui::Event::Text("!".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "ab!\ncd\nef");
    let mut h = typing_in("ab\ncd\nef");
    h.state_mut().run("editor.setMoveAllCursors", json!({"value": true}));
    h.state_mut().run("select.addCursorAbove", json!({}));
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    h.event(egui::Event::Text("!".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "ab!\ncd!\nef");
}

/// Dragging the selection with the mouse moves the text; a drag from outside it selects.
#[test]
fn the_selection_is_dragged_to_another_line() {
    let mut h = typing_in("word here\nthere");
    let select = json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 4}});
    h.state_mut().run("select.set", select);
    h.run();
    let at = |h: &Harness<'static, App>, block, off| {
        h.state().editor.point_of(&h.state().session.tab.doc, pyrite_engine::model::Pos::new(block, off)).unwrap()
    };
    let (from, to) = (at(&h, 0, 2), at(&h, 1, 5));
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.hover_at(from);
    h.step();
    h.event(button(from, true));
    h.step();
    h.hover_at(from + (to - from) * 0.5);
    h.step();
    h.hover_at(to);
    h.step();
    h.event(button(to, false));
    h.step();
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), " here\ntherewore".replace("wore", "word"));
}

/// A session using a small dictionary of our own, on `text`, the caret at its end.
fn spelling(name: &str, text: &str) -> (std::path::PathBuf, Harness<'static, App>) {
    let dir = temp_root().join(format!("pyrite-ui-spell-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("xx.aff"), "SET UTF-8\nTRY abcdefghijklmnopqrstuvwxyz\n").unwrap();
    std::fs::write(dir.join("xx.dic"), "3\nbonjour\nmonde\nmaison\n").unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::from_text(text).unwrap());
    s.spell.folders = vec![dir.clone()];
    s.run("spell.toggleLanguage", &json!({"language": "xx"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    (dir, h)
}

/// Right click on a misspelled word: its suggestions, which replace it, one undo step; Add to
/// Dictionary makes it known. Elsewhere, the plain menu.
#[test]
fn a_misspelled_word_offers_corrections() {
    let (dir, mut h) = spelling("menu", "bonjuor monde\nautre\nfin");
    let doc = h.state().session.tab.doc.clone();
    let p = h.state().editor.point_of(&doc, pyrite_engine::model::Pos::new(0, 3)).expect("shown");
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
    // The suggestions come from another thread.
    for _ in 0..200 {
        h.step();
        if h.query_by_label("bonjour").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(h.query_by_label("Add to Dictionary").is_some());
    h.get_by_label("bonjour").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "bonjour monde\nautre\nfin");
    h.state_mut().run("edit.undo", json!({}));
    assert_eq!(h.state().session.tab.doc.plain_text(), "bonjuor monde\nautre\nfin");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The download goes through a dialog that says what it means; Cancel, which has the focus,
/// leaves nothing done. Agents must say they accept.
#[test]
fn downloading_a_dictionary_warns_first() {
    let (dir, mut h) = spelling("download", "mot");
    h.state_mut().run("spell.download", json!({}));
    h.run();
    assert!(h.state().download.is_some(), "it asks first");
    assert!(h.query_by_label("This goes out on the network").is_some());
    assert!(h.query_by_label("GitHub's privacy statement").is_some());
    assert!(h.state_mut().session.run("spell.download", &json!({"language": "fr"})).is_err(), "no consent, no network");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().download.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// An atlas rebuilt between two frames' starts, both seeing it nearly empty, is still noticed
/// by what the frame between them put in it (the web version's first screen, its text garbled).
#[test]
fn an_atlas_rebuilt_early_is_noticed() {
    let mut h = harness(Session::new(pyrite_engine::model::Document::from_text("text").unwrap()));
    h.run();
    let look = &mut h.state_mut().look;
    let before = look.fonts_key();
    look.note_atlas((0.01, 1.0));
    let same = look.fonts_key();
    look.note_fill(0.3);
    look.note_atlas((0.01, 1.0));
    assert_ne!(look.fonts_key(), same, "{before}");
    look.note_fill(0.3);
    look.note_atlas((0.3, 1.0));
    let steady = look.fonts_key();
    look.note_fill(0.3);
    look.note_atlas((0.3, 1.0));
    assert_eq!(look.fonts_key(), steady, "nothing rebuilt");
}

/// The right panel shows the open note's local graph, which follows the note; a dot's colour
/// comes from the first group that finds it.
#[test]
fn the_side_panel_shows_the_notes_local_graph() {
    let (dir, mut s) = vault("side-graph");
    std::fs::write(dir.join("C.md"), "alone\n").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("workspace.showLocalGraph", &json!({})).unwrap();
    s.run("graph.addGroup", &json!({"query": "file:B", "color": "#102030"})).unwrap();
    let mut h = harness(s);
    h.run_steps(2);
    let ids = |h: &Harness<'static, App>| -> Vec<String> {
        let mut v: Vec<String> = h.state().side_graph.data().nodes.iter().map(|n| n.id.clone()).collect();
        v.sort();
        v
    };
    assert_eq!(ids(&h), ["A.md", "sub/B.md"], "the note and what links to it");
    let b = h.state().side_graph.data().nodes.iter().find(|n| n.id == "sub/B.md").unwrap();
    assert_eq!(b.color, Some([16, 32, 48]));
    h.state_mut().run("file.open", json!({"path": "C.md"}));
    h.run_steps(2);
    assert_eq!(ids(&h), ["C.md"], "it follows the open note");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Over the graph view: a force changed heats the simulation up again with it; sections of
/// settings open; a new group shows.
#[test]
fn the_graph_views_settings_act_on_it() {
    let (dir, mut s) = vault("graph-settings");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("graph.openGlobal", &json!({})).unwrap();
    let mut h = harness(s);
    h.run_steps(2);
    for _ in 0..600 {
        h.step();
        if !h.state().graph.moving() {
            break;
        }
    }
    assert!(!h.state().graph.moving(), "it settled");
    h.state_mut().run("graph.setForces", json!({"repel": 500}));
    h.run_steps(2);
    assert!(h.state().graph.moving(), "the new force moves the dots");
    h.get_by_label("Groups").click();
    h.run_steps(2);
    h.get_by_label("New Colour Group").click();
    h.run_steps(2);
    assert_eq!(h.state().session.options.graph.groups.len(), 1);
    h.get_by_label("Display").click();
    h.run_steps(2);
    assert!(h.query_by_label("Node size").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// In a narrow window the formatting bar wraps: every button stays inside the note's pane,
/// where a click reaches it.
#[test]
fn the_formatting_bar_stays_in_a_narrow_pane() {
    let mut h = harness(Session::new(pyrite_engine::model::Document::from_text("text").unwrap()));
    h.run();
    let panel_left = h.get_by_label("Show Backlinks").rect().min.x;
    let bar = h.get_by_label("Insert Diagram").rect();
    assert!(bar.max.x <= panel_left, "{bar:?} reaches past {panel_left}");
}

/// A board with three cards, drawn.
fn board(name: &str) -> (std::path::PathBuf, Harness<'static, App>, [String; 3]) {
    let (dir, mut s) = vault(name);
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    let mut add = |text: &str, x: i64| {
        let r = s.run("canvas.addCard", &json!({"text": text, "x": x, "y": 0, "width": 120, "height": 60})).unwrap();
        r["id"].as_str().unwrap().to_string()
    };
    let ids = [add("A", 0), add("B", 200), add("C", 400)];
    let mut h = harness(s);
    h.run_steps(3);
    (dir, h, ids)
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

fn drag_with(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2, mods: Modifiers) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: mods,
    };
    h.event(egui::Event::ModifiersChanged(mods));
    h.hover_at(from);
    h.step();
    h.event(button(from, true));
    h.step();
    h.hover_at(from + (to - from) * 0.5);
    h.step();
    h.hover_at(to);
    h.step();
    h.event(button(to, false));
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

/// Shift+click adds cards to the selection; dragging one moves them all; Delete removes them.
#[test]
fn several_cards_are_selected_moved_and_removed() {
    let (dir, mut h, [a, b, c]) = board("board-select");
    let centre =
        |h: &Harness<'static, App>, id: &str| h.state().board.screen_rect(&h.state().session, id).unwrap().center();
    let x =
        |h: &Harness<'static, App>, id: &str| h.state().session.tab.canvas.as_ref().unwrap().canvas.card(id).unwrap().x;
    let (pa, pb) = (centre(&h, &a), centre(&h, &b));
    press(&mut h, pa, egui::PointerButton::Primary, Modifiers::NONE);
    press(&mut h, pb, egui::PointerButton::Primary, Modifiers::SHIFT);
    assert_eq!(h.state().board.selected_cards(), [a.clone(), b.clone()]);
    drag_with(&mut h, pa, pa + egui::vec2(0.0, 80.0), Modifiers::NONE);
    h.run();
    let card =
        |h: &Harness<'static, App>, id: &str| h.state().session.tab.canvas.as_ref().unwrap().canvas.card(id).unwrap().y;
    assert!(card(&h, &a) > 10 && card(&h, &b) == card(&h, &a), "both moved");
    assert_eq!((card(&h, &c), x(&h, &c)), (0, 400), "the third stayed");
    h.key_press(Key::Delete);
    h.run();
    let left = h.state().session.tab.canvas.as_ref().unwrap().canvas.nodes.len();
    assert_eq!(left, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A dragged card snaps to the grid and to the other cards' edges (on by default); Mod+D
/// duplicates the selection and selects the copies; a read-only board moves nothing; a command
/// that asks to show a place (a group jumped to) brings it into view and selects it.
#[test]
fn the_board_snaps_duplicates_and_turns_read_only() {
    let (dir, mut h, [a, b, _]) = board("board-snap");
    let card = |h: &Harness<'static, App>, id: &str| {
        h.state().session.tab.canvas.as_ref().unwrap().canvas.card(id).unwrap().clone()
    };
    let zoom = h.state().board.screen_rect(&h.state().session, &a).unwrap().width() / 120.0;
    let pa = h.state().board.screen_rect(&h.state().session, &a).unwrap().center();
    // Down by 33 units: onto the grid (40), not 33.
    h.state_mut().run("canvas.setSnap", json!({"objects": false}));
    drag_with(&mut h, pa, pa + egui::vec2(0.0, 33.0 * zoom), Modifiers::NONE);
    h.run();
    assert_eq!(card(&h, &a).y % 20, 0, "on the grid: {}", card(&h, &a).y);
    // Right by 75 units: its right edge (195) onto B's left edge (200), 5 away.
    h.state_mut().run("canvas.setSnap", json!({"objects": true, "grid": false}));
    let pa = h.state().board.screen_rect(&h.state().session, &a).unwrap().center();
    drag_with(&mut h, pa, pa + egui::vec2(75.0 * zoom, 0.0), Modifiers::NONE);
    h.run();
    assert_eq!(card(&h, &a).x + 120, card(&h, &b).x, "onto B's edge");

    h.state_mut().board.clear_selection();
    let pb = h.state().board.screen_rect(&h.state().session, &b).unwrap().center();
    press(&mut h, pb, egui::PointerButton::Primary, Modifiers::NONE);
    h.key_press_modifiers(Modifiers::COMMAND, Key::D);
    h.run();
    let nodes = h.state().session.tab.canvas.as_ref().unwrap().canvas.nodes.len();
    assert_eq!(nodes, 4);
    let copy = h.state().board.selected_cards();
    assert!(copy.len() == 1 && copy[0] != b, "the copy is selected: {copy:?}");

    h.state_mut().run("canvas.setReadOnly", json!({"on": true}));
    h.run();
    let before = card(&h, &b).x;
    let pb = h.state().board.screen_rect(&h.state().session, &b).unwrap().center();
    drag_with(&mut h, pb, pb + egui::vec2(0.0, 100.0), Modifiers::NONE);
    h.run();
    assert_eq!(card(&h, &b).x, before);
    assert_eq!(card(&h, &b).y, 0, "nothing moves on a read-only board");

    h.state_mut().run("canvas.setReadOnly", json!({"on": false}));
    h.state_mut().run("canvas.addGroup", json!({"label": "Far", "x": 5000, "y": 5000, "width": 200, "height": 100}));
    h.state_mut().run("canvas.jumpToGroup", json!({"group": "Far"}));
    h.run();
    let g = h.state().board.selected_cards();
    assert_eq!(g.len(), 1);
    let shown = h.state().board.screen_rect(&h.state().session, &g[0]).unwrap();
    let view = h.state().board.view_rect();
    assert!(view.contains_rect(shown), "{shown:?} in {view:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Shift and a drag on the board draw a box: the cards all inside it are selected.
#[test]
fn a_box_selects_the_cards_inside_it() {
    let (dir, mut h, [a, b, _]) = board("board-band");
    let rect = |h: &Harness<'static, App>, id: &str| h.state().board.screen_rect(&h.state().session, id).unwrap();
    let (ra, rb) = (rect(&h, &a), rect(&h, &b));
    drag_with(
        &mut h,
        ra.left_top() - egui::vec2(20.0, 20.0),
        rb.right_bottom() + egui::vec2(10.0, 10.0),
        Modifiers::SHIFT,
    );
    assert_eq!(h.state().board.selected_cards(), [a, b]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A right click on a card offers its colours; on an arrow, its ends and direction.
#[test]
fn the_board_menu_colours_cards_and_edits_arrows() {
    let (dir, mut h, [a, b, _]) = board("board-menu");
    h.state_mut().run("canvas.connect", json!({"from": a, "to": b}));
    h.run();
    let p = h.state().board.screen_rect(&h.state().session, &a).unwrap().center();
    press(&mut h, p, egui::PointerButton::Secondary, Modifiers::NONE);
    h.run_steps(2);
    h.get_by_label("Colour 2").click();
    h.run();
    let canvas = |h: &Harness<'static, App>| h.state().session.tab.canvas.as_ref().unwrap().canvas.clone();
    assert_eq!(canvas(&h).card(&a).unwrap().color.as_deref(), Some("2"));
    let middle = {
        let (ra, rb) = (
            h.state().board.screen_rect(&h.state().session, &a).unwrap(),
            h.state().board.screen_rect(&h.state().session, &b).unwrap(),
        );
        egui::pos2((ra.right() + rb.left()) / 2.0, ra.center().y)
    };
    press(&mut h, middle, egui::PointerButton::Secondary, Modifiers::NONE);
    h.run_steps(2);
    h.get_by_label("Arrow at start").click();
    h.run();
    assert_eq!(canvas(&h).edges[0].from_end.as_deref(), Some("arrow"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Keys never reach a note hidden behind a window: with Local History or Agent Control open,
/// typing changes nothing.
#[test]
fn a_window_over_the_note_keeps_the_keys_from_it() {
    let (dir, mut s) = vault("keys-behind");
    s.snapshots = Some(dir.join(".cache-recovery"));
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let before = h.state().session.tab.doc.plain_text();
    h.state_mut().run("recovery.list", json!({}));
    h.run();
    assert!(h.state().history.is_some());
    h.event(egui::Event::Text("x".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), before, "Local History");
    h.state_mut().history = None;
    h.state_mut().run("tools.agentControl", json!({}));
    h.run();
    assert!(h.state().agent_window);
    h.event(egui::Event::Text("x".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), before, "Agent Control");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tab_indents_the_list_item_and_keeps_the_keyboard_in_the_note() {
    let doc = pyrite_engine::model::Document::from_text("- one\n- item").unwrap();
    let mut s = Session::new(doc);
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 6}, "focus": {"block": 1, "off": 6}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "- one\n\t- item");
    // A focus moved to a widget by Tab would take the text instead of the note.
    h.input_mut().events.push(egui::Event::Text("s".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "- one\n\t- items");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "- one\n- items");
}

#[test]
fn tab_does_not_edit_in_reading_view() {
    let doc = pyrite_engine::model::Document::from_text("- item").unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "- item");
}

#[test]
fn typing_in_the_window_pairs_brackets() {
    let mut h = harness(Session::new(pyrite_engine::model::Document::new()));
    h.run();
    h.input_mut().events.push(egui::Event::Text("(".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "()");
}

#[test]
fn the_line_numbers_take_a_margin_and_the_readable_width_lets_go() {
    let doc = pyrite_engine::model::Document::from_text("first\nsecond").unwrap();
    // Wide enough that the readable width is narrower than the pane.
    let mut h = Harness::builder().with_size(egui::vec2(1800.0, 600.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(Session::new(doc)),
    );
    h.run();
    let bare = h.state().editor.lines.first().map(|l| l.origin.x).unwrap();
    h.state_mut().run("editor.setLineNumbers", json!({"value": true}));
    h.run();
    let numbered = h.state().editor.lines.first().map(|l| l.origin.x).unwrap();
    assert!(numbered > bare, "the text moves right of the numbers: {bare} then {numbered}");
    h.state_mut().run("editor.setLineNumbers", json!({"value": false}));
    h.state_mut().run("editor.setReadableLength", json!({"value": false}));
    h.run();
    let wide = h.state().editor.lines.first().map(|l| l.origin.x).unwrap();
    assert!(wide < bare, "without the readable width the note starts at the pane's left: {bare} then {wide}");
}

#[test]
fn back_and_forward_are_keys_and_buttons() {
    let dir = temp_root().join(format!("pyrite-ui-road-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "a").unwrap();
    std::fs::write(dir.join("B.md"), "b").unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::ArrowLeft);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "a");
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::ArrowRight);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "b");
    h.event(egui::Event::PointerButton {
        pos: egui::pos2(500.0, 300.0),
        button: egui::PointerButton::Extra1,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "a");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folded_list_item_hides_what_is_under_it() {
    let doc = pyrite_engine::model::Document::from_text("- a\n\t- b\n\t\t- c\n- d").unwrap();
    let mut s = Session::new(doc);
    s.run("format.toggleFold", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let shown: Vec<usize> = h.state().editor.lines.iter().map(|l| l.block).collect();
    assert_eq!(shown, vec![0, 3]);
}

/// Export to PDF from the window asks for its options first, as Obsidian does; Escape asks no
/// more; the choices are kept for the next time.
#[test]
fn export_to_pdf_asks_for_its_options() {
    let (dir, mut s) = vault("export-pdf");
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.exportPdf", json!({}));
    h.run();
    assert!(!dir.join("A.pdf").exists(), "it asks first");
    h.get_by_label("Landscape").click();
    h.run();
    h.get_by_label("Page numbers").click();
    h.run();
    use egui_kittest::kittest::NodeT;
    let is_button = |n: &egui_kittest::Node<'_>| n.accesskit_node().role() == egui::accesskit::Role::Button;
    h.query_all_by_label("Export to PDF").rfind(is_button).unwrap().click();
    h.run();
    let pdf = String::from_utf8_lossy(&std::fs::read(dir.join("A.pdf")).unwrap()).into_owned();
    assert!(pdf.contains("/MediaBox [0 0 841.89 595.28]"), "on its side");
    assert!(h.query_by_label("Page numbers").is_none(), "the dialog closed");
    // Again: the same choices, ticked; Escape closes without exporting.
    std::fs::remove_file(dir.join("A.pdf")).unwrap();
    h.state_mut().run("file.exportPdf", json!({}));
    h.run();
    assert_eq!(NodeT::accesskit_node(&h.get_by_label("Landscape")).toggled(), Some(egui::accesskit::Toggled::True));
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Page numbers").is_none() && !dir.join("A.pdf").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The fold arrows in the margin (Obsidian's): none while the pointer is elsewhere; beside a
/// heading the pointer is over; always beside a folded one; a click folds and unfolds.
#[test]
fn the_margin_arrows_fold_and_unfold() {
    let doc = pyrite_engine::model::Document::from_text(
        "# Top
text
## Part
- a
	- b
end",
    )
    .unwrap();
    let mut h = harness(Session::new(doc));
    h.run();
    let arrows = |h: &Harness<'static, App>| h.query_all_by_label("Toggle Fold").count();
    h.event(egui::Event::PointerGone);
    h.run();
    assert_eq!(arrows(&h), 0, "the pointer is elsewhere");
    // Over the heading « Part » (block 2): its arrow shows, and a click folds it.
    let part = h.state().editor.lines.iter().find(|l| l.block == 2).map(|l| l.origin + egui::vec2(20.0, 5.0)).unwrap();
    h.event(egui::Event::PointerMoved(part));
    h.run();
    assert_eq!(arrows(&h), 1);
    h.get_by_label("Toggle Fold").click();
    h.run();
    assert!(h.state().session.tab.doc.block(2).unwrap().folded, "folded");
    let shown: Vec<usize> = h.state().editor.lines.iter().map(|l| l.block).collect();
    assert_eq!(shown, vec![0, 1, 2], "what was under it is hidden");
    // Folded, its arrow stays with the pointer gone; a click unfolds it.
    h.event(egui::Event::PointerGone);
    h.run();
    assert_eq!(arrows(&h), 1);
    h.get_by_label("Toggle Fold").click();
    h.run();
    assert!(!h.state().session.tab.doc.block(2).unwrap().folded, "unfolded");
}

#[test]
fn the_clipboard_html_goes_with_a_paste_but_not_a_plain_one() {
    let mut h = harness(Session::new(pyrite_engine::model::Document::new()));
    h.state_mut().clipboard_html = Some(|| Some("<b>x</b>".to_string()));
    h.run();
    h.event(egui::Event::Paste("x".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "**x**");
    h.state_mut().run("select.all", json!({}));
    h.event_modifiers(egui::Event::Paste("x".into()), Modifiers::COMMAND | Modifiers::SHIFT);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "x");
}

/// Owner's request (2026-12-02): a copy puts the selection on the clipboard as its Markdown and
/// as HTML (a webmail pastes it formatted); pasted back into Pyrite, its Markdown comes back.
#[test]
fn a_copy_carries_html_and_pyrite_pastes_its_markdown() {
    thread_local! {
        static COPIED: std::cell::RefCell<Option<(String, String)>> = const { std::cell::RefCell::new(None) };
    }
    let doc = pyrite_engine::model::Document::from_text("Un **gras** et [[Note|lien]]").unwrap();
    let mut h = harness(Session::new(doc));
    h.state_mut().copy_html = Some(|text, html| {
        COPIED.with(|c| *c.borrow_mut() = Some((text.to_string(), html.to_string())));
        true
    });
    h.state_mut().clipboard_html = Some(|| COPIED.with(|c| c.borrow().as_ref().map(|(_, html)| html.clone())));
    h.run();
    h.state_mut().run("select.all", json!({}));
    h.event(egui::Event::Copy);
    h.run();
    h.run();
    let (text, html) = COPIED.with(|c| c.borrow().clone()).expect("copied with its HTML");
    assert_eq!(text, "Un **gras** et [[Note|lien]]");
    assert!(html.contains("Un <strong>gras</strong> et lien"), "{html}");
    // Pasted into Pyrite: the Markdown, not the HTML read back.
    h.state_mut().run("caret.docEnd", json!({}));
    h.event(egui::Event::Paste(text));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "Un **gras** et [[Note|lien]]Un **gras** et [[Note|lien]]");
}

/// The explorer (#28): Alt+click selects, a row dragged onto a folder moves into it (with the
/// rows selected with it), deleting asks only when the setting says so.
#[test]
fn explorer_rows_are_selected_dragged_and_deleted() {
    let (dir, mut s) = vault("explorer-drag");
    std::fs::write(dir.join("C.md"), "").unwrap();
    s.run("vault.rebuildCache", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let selected =
        |h: &Harness<'static, App>| -> Vec<String> { h.state().session.explorer.selected.iter().cloned().collect() };
    h.state_mut().run("file.open", json!({"path": "A.md"}));
    h.run();
    h.get_by_label("C").click_modifiers(Modifiers::ALT);
    h.run();
    assert_eq!(selected(&h), ["C.md"], "the open note isn't taken along");
    h.state_mut().run("files.select", json!({"paths": ["A.md"], "mode": "add"}));
    h.run();
    assert_eq!(selected(&h), ["A.md", "C.md"]);
    // Dragged onto `sub`: both go.
    let (from, to) = (h.get_by_label("C").rect().center(), h.get_by_label("sub").rect().center());
    drag(&mut h, from, to);
    h.run();
    assert!(dir.join("sub/A.md").exists() && dir.join("sub/C.md").exists(), "moved into sub/");
    assert!(selected(&h).is_empty());

    // Without confirmation, at once.
    h.state_mut().session.run("files.setConfirmDelete", &json!({"value": false})).unwrap();
    h.state_mut().panel_ask(crate::shell::Ask::Delete("sub/C.md".into()));
    h.run();
    assert!(h.state().confirm_delete.is_none() && dir.join(".trash/C.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-11-10): Vim's keys. In normal mode the keys typed are commands, `i`
/// types, Escape comes back; a key with Mod still runs its shortcut; the caret is a block and
/// the status bar says the mode.
#[test]
fn vim_keys_are_commands_in_normal_mode_and_text_in_insert_mode() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("abc").unwrap());
    s.run("editor.setKeymap", &json!({"keymap": "vim"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    let typed = |h: &mut Harness<'static, App>, key: Key, text: &str| {
        h.key_press(key);
        h.input_mut().events.push(egui::Event::Text(text.into()));
        h.run();
    };
    let text = |h: &Harness<'static, App>| h.state().session.tab.doc.plain_text();
    typed(&mut h, Key::X, "x");
    assert_eq!(text(&h), "bc", "x deletes the character");
    assert!(h.state().editor.block_caret);
    assert!(h.state().status_parts().iter().any(|p| p == "Normal"), "{:?}", h.state().status_parts());
    typed(&mut h, Key::I, "i");
    assert!(!h.state().editor.block_caret);
    typed(&mut h, Key::Z, "z");
    assert_eq!(text(&h), "zbc", "insert mode types");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().session.keys.mode, pyrite_engine::keymap::Mode::Normal);
    typed(&mut h, Key::D, "d");
    assert!(h.state().status_parts().iter().any(|p| p == "Normal d"), "the keys waiting show");
    typed(&mut h, Key::D, "d");
    assert_eq!(text(&h), "");
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    assert!(h.state().palette.is_some(), "Mod+P is still the palette");
}

/// Vim's insert mappings from the keyboard (`:imap jk <Esc>`): `j` waits, `k` after it leaves
/// insert mode; `j` and another character type both; text that begins no mapping is typed as
/// ever.
#[test]
fn vim_insert_mappings_from_the_keyboard() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("abc").unwrap());
    s.run("editor.setKeymap", &json!({"keymap": "vim"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}})).unwrap();
    s.run("keys.press", &json!({"keys": ":imap jk <lt>Esc><CR>"})).unwrap();
    let mut h = harness(s);
    h.run();
    let typed = |h: &mut Harness<'static, App>, key: Key, text: &str| {
        h.key_press(key);
        h.input_mut().events.push(egui::Event::Text(text.into()));
        h.run();
    };
    let text = |h: &Harness<'static, App>| h.state().session.tab.doc.plain_text();
    typed(&mut h, Key::I, "i");
    typed(&mut h, Key::Z, "z");
    typed(&mut h, Key::J, "j");
    assert_eq!(text(&h), "zabc", "j waits");
    typed(&mut h, Key::X, "x");
    assert_eq!(text(&h), "zjxabc", "then it is typed, with what follows");
    typed(&mut h, Key::J, "j");
    typed(&mut h, Key::K, "k");
    assert_eq!(text(&h), "zjxabc");
    assert_eq!(h.state().session.keys.mode, pyrite_engine::keymap::Mode::Normal, "jk leaves insert mode");
}

/// Vim's line at the bottom: `/` opens it in the status bar, what is typed goes into it, Enter
/// searches; `Ctrl+D` goes down half the view.
#[test]
fn vim_search_line_shows_in_the_status_bar() {
    let text = (0..60).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    let mut s = Session::new(pyrite_engine::model::Document::from_text(&text).unwrap());
    s.run("editor.setKeymap", &json!({"keymap": "vim"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    for (key, t) in [(Key::Slash, "/"), (Key::Num4, "4"), (Key::Num2, "2")] {
        h.key_press(key);
        h.input_mut().events.push(egui::Event::Text(t.into()));
        h.run();
    }
    assert!(h.state().status_parts().iter().any(|p| p == "/42"), "{:?}", h.state().status_parts());
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(42, 5));
    assert!(h.state().session.keys.view_rows > 0, "the window says how many rows it shows");
    let before = h.state().session.tab.sel.focus.block;
    h.key_press_modifiers(Modifiers::CTRL, Key::D);
    h.run();
    assert_eq!(h.state().session.tab.sel.focus.block, before + h.state().session.keys.view_rows / 2);
}

/// Vim's block and replace modes from the keyboard: `Ctrl+Q` starts a block (`Ctrl+V` still
/// pastes: Mod+V is Pyrite's), `R` types over; the window tells the engine what it shows.
#[test]
fn vim_block_and_replace_modes_from_the_keyboard() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("abc\ndef").unwrap());
    s.run("editor.setKeymap", &json!({"keymap": "vim"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.run();
    assert_eq!(h.state().session.keys.screen.lines, Some((0, 1)), "the lines in view");
    h.key_press_modifiers(Modifiers::CTRL, Key::Q);
    h.run();
    assert_eq!(h.state().session.keys.mode, pyrite_engine::keymap::Mode::VisualBlock);
    assert!(h.state().status_parts().iter().any(|p| p == "Visual Block"));
    h.key_press(Key::Escape);
    h.run();
    h.key_press_modifiers(Modifiers::CTRL, Key::V);
    h.run();
    assert_eq!(h.state().session.keys.mode, pyrite_engine::keymap::Mode::Normal, "Ctrl+V is no block");
    for (key, t) in [(Key::R, "R"), (Key::X, "x")] {
        h.key_press(key);
        h.input_mut().events.push(egui::Event::Text(t.into()));
        h.run();
    }
    assert_eq!(h.state().session.tab.doc.plain_text(), "xbc\ndef", "replace mode types over");
    assert!(h.state().status_parts().iter().any(|p| p == "Replace"));
}

/// A base in its tab: the arrows select cells (`bases.select`'s keys), Enter edits one, typing
/// and Enter write the note; every layout draws, with nodes of the theme's vocabulary.
#[test]
fn a_base_is_edited_from_the_keyboard_and_drawn_in_each_layout() {
    let (dir, mut s) = vault("base-keys");
    std::fs::create_dir_all(dir.join("Books")).unwrap();
    for (t, status) in [("Dune", "done"), ("Ubik", "todo")] {
        std::fs::write(dir.join(format!("Books/{t}.md")), format!("---\nstatus: {status}\ndone: false\n---\n# {t}\n"))
            .unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("bases.new", &json!({"name": "Library", "folder": ""})).unwrap();
    s.run("bases.setFilter", &json!({"filter": "file.inFolder(\"Books\")", "global": true})).unwrap();
    s.run("bases.setColumns", &json!({"columns": ["file.name", "status", "done"]})).unwrap();
    s.run("bases.setSummary", &json!({"property": "done", "summary": "Checked"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("bases.select", json!({"row": 0, "col": 0}));
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowDown);
    h.run();
    let cursor = h.state().session.tab.base.as_ref().unwrap().cursor.unwrap();
    assert_eq!((cursor.row, cursor.col), (1, 1), "on Ubik's status");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().base_view.is_typing());
    h.event(egui::Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
    h.event(egui::Event::Text("reading".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let ubik = std::fs::read_to_string(dir.join("Books/Ubik.md")).unwrap();
    assert!(ubik.contains("status: reading"), "{ubik}");
    assert!(!h.state().base_view.is_typing());
    for layout in ["bases.viewCards", "bases.viewList", "bases.viewKanban", "bases.viewTable"] {
        h.state_mut().run(layout, json!({}));
        h.run();
    }
    h.state_mut().run("bases.setGroup", json!({"property": "status"}));
    h.state_mut().run("bases.viewKanban", json!({}));
    h.run();
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A PDF in its tab: its pages drawn, Page Down and the arrows turn them (`media.*`'s keys),
/// a search highlights; a picture fits, zooms from the scale shown; a sound shows its card;
/// a PDF embedded in a note shows its page. Nodes of the theme's vocabulary only.
#[test]
fn media_tabs_draw_and_take_their_keys() {
    let (dir, mut s) = vault("media-keys");
    let long: String = (0..140).map(|i| format!("Line {i} of the paper.\n\n")).collect();
    let doc = pyrite_engine::model::Document::from_text(&format!("# Paper\n\nentropy\n\n{long}")).unwrap();
    let (pdf, _) = pyrite_engine::pdf::export(&doc, &pyrite_engine::pdf::Options::default()).unwrap();
    std::fs::write(dir.join("paper.pdf"), pdf).unwrap();
    let img = image::RgbaImage::from_pixel(400, 300, image::Rgba([10, 120, 200, 255]));
    img.save(dir.join("pic.png")).unwrap();
    std::fs::write(dir.join("song.mp3"), b"ID3").unwrap();
    std::fs::write(dir.join("Note.md"), "See:\n\n![[paper.pdf#page=2&height=200]]\n\n![[song.mp3]]\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "paper.pdf"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.run();
    assert!(!h.state().media_view.shown_scale.is_nan() && h.state().media_view.shown_scale > 0.0);
    h.key_press(Key::PageDown);
    h.run();
    assert_eq!(h.state().session.tab.media.as_ref().unwrap().page, 1);
    h.key_press(Key::ArrowLeft);
    h.run();
    assert_eq!(h.state().session.tab.media.as_ref().unwrap().page, 0);
    h.key_press(Key::End);
    h.run();
    h.run();
    let m = h.state().session.tab.media.as_ref().unwrap();
    assert_eq!(m.page + 1, m.pages, "End: the last page, and the scroll doesn't take it back");
    h.state_mut().run("media.find", json!({"text": "entropy"}));
    h.run();
    assert_eq!(h.state().session.tab.media.as_ref().unwrap().matches.len(), 1);
    h.state_mut().run("media.rotate", json!({}));
    h.run();
    // A picture: as big as fits, never bigger than its size; a zoom step from there.
    h.state_mut().run("file.open", json!({"path": "pic.png"}));
    h.run();
    let fit = h.state().media_view.shown_scale;
    assert!(fit > 0.0 && fit <= 1.0, "{fit}");
    h.key_press(Key::Equals);
    h.run();
    let z = h.state().session.tab.media.as_ref().unwrap().zoom;
    assert_eq!(z, pyrite_engine::media::Zoom::Scale(f64::from(fit) * 1.25));
    h.state_mut().run("file.open", json!({"path": "song.mp3"}));
    h.run();
    h.state_mut().run("file.open", json!({"path": "Note.md"}));
    h.run();
    h.run();
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// #31: text chosen on a PDF's page by dragging over it (as in Obsidian's PDF view), shown as
/// a selection; Mod+C copies it; a click lets it go.
#[test]
fn a_pdfs_text_is_chosen_by_dragging_and_copied() {
    let (dir, mut s) = vault("media-choose");
    std::fs::write(dir.join("Choose.md"), "The quick brown fox.\n\nIt jumps.").unwrap();
    s.run("file.open", &json!({"path": "Choose.md"})).unwrap();
    s.run("file.exportPdf", &json!({"title": false})).unwrap();
    s.run("file.open", &json!({"path": "Choose.pdf"})).unwrap();
    let mut h = harness(s);
    for _ in 0..3 {
        h.run();
    }
    let (_, page) = *h.state().media_view.shown_pages().first().expect("the page shows");
    // From the page's top left corner (the first letter is the nearest) to its middle, under
    // the text (the last letter is).
    let from = page.min + egui::vec2(2.0, 2.0);
    let to = page.center();
    h.event(egui::Event::PointerMoved(from));
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.run();
    for k in 1..=4 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.run();
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    assert_eq!(h.state().media_view.chosen_text().as_deref(), Some("The quick brown fox.\nIt jumps."));
    h.event(egui::Event::Copy);
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t.starts_with("The quick")));
    assert!(copied, "{:?}", h.output().platform_output.commands);
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    assert_eq!(h.state().media_view.chosen_text(), None, "a click lets it go");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_locked_pdf_asks_its_password_then_shows_its_outline() {
    let (dir, mut s) = vault("media-locked");
    std::fs::write(dir.join("locked.pdf"), include_bytes!("../../engine/src/media/testdata/locked.pdf")).unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "locked.pdf"})).unwrap();
    let mut h = harness(s);
    h.run();
    // The password field and its button.
    h.get_by_label("Unlock PDF");
    h.state_mut().run("media.unlock", json!({"password": "sesame"}));
    h.run();
    assert_eq!(h.state().session.tab.media.as_ref().unwrap().pages, 2);
    // The right sidebar's Outline view (owner's request, 2026-11-12): the outline's entries, a
    // thumbnail per page; an entry leads to its page.
    h.state_mut().run("media.showOutline", json!({"show": true}));
    h.run();
    h.run();
    let w = &h.state().session.workspace;
    assert!(w.right_sidebar && w.right_view == pyrite_engine::RightView::Outline);
    assert_eq!(h.state().media_view.thumbs_len(), 2);
    h.get_by_label("Été").click();
    h.run();
    assert_eq!(h.state().session.tab.media.as_ref().unwrap().page, 1);
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-11-12): a property's name clicked to rename it kept the keyboard: a click
/// in the note or the title then left the caret in the name field, which asked for the focus
/// again at every frame. It asks once, when it opens.
#[test]
fn a_property_name_being_renamed_lets_the_focus_go() {
    let (dir, s) = note_with_properties("namefocus", "auteur: Moi");
    let mut h = harness(s);
    h.run();
    h.get_by_label("auteur").click();
    h.run();
    h.run();
    let field = h.ctx.memory(|m| m.focused());
    assert!(field.is_some(), "the name field took the keyboard");
    // Elsewhere (the note, the title) takes it.
    let elsewhere = egui::Id::new("elsewhere");
    h.ctx.memory_mut(|m| m.request_focus(elsewhere));
    h.run();
    h.run();
    assert_ne!(h.ctx.memory(|m| m.focused()), field, "the name field let it go");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-11-12): Move File asks where with the same folder list from the
/// palette as from a file's menu (it gave a form of its parameters).
#[test]
fn move_file_asks_for_a_folder_from_the_palette_as_from_the_menu() {
    let (dir, mut s) = vault("movepicker");
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("vault.moveFile", json!({}));
    h.run();
    let folders = |h: &Harness<'static, App>| {
        h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| (c.command, c.folders, c.items.clone()))
    };
    let (command, is_folders, items) = folders(&h).expect("a folder to choose");
    assert_eq!((command, is_folders), ("vault.moveFile", true));
    assert!(items.iter().any(|f| f == "sub"), "{items:?}");
    h.state_mut().palette = None;
    h.state_mut().ask_move("A.md".into());
    h.run();
    assert_eq!(folders(&h).map(|f| (f.0, f.1)), Some(("vault.moveFile", true)), "the menu's is the same");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-11-12): every search is in the search pane. Mod+F opens it on the
/// open note; Enter (or F3) selects the next match in the note.
#[test]
fn find_in_file_searches_the_note_in_the_pane_and_enter_goes_to_the_match() {
    let (dir, mut s) = vault("findpane");
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    s.workspace.left_view = pyrite_engine::LeftView::Files;
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    h.run();
    {
        let s = &h.state().session;
        assert_eq!(s.workspace.left_view, pyrite_engine::LeftView::Search);
        assert_eq!(s.search_file.as_ref().map(|f| f.as_str()), Some("A.md"));
    }
    h.input_mut().events.push(egui::Event::Text("alpha".into()));
    h.run();
    h.run();
    assert!(h.query_by_label("Search the Whole Vault").is_some(), "the pane says where it looks");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(h.state().session.selected_text(), "alpha");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Commands whose one text (or number) the palette asks for in a prompt: the fitting way, as
/// nothing lists their values (a title, a word, a number of days).
const PALETTE_PROMPTS: &[&str] = &[
    "document.setTitle",
    "link.extractSelection",
    "link.renameHeading",
    "bookmark.addGroup",
    "workspaces.save",
    "bookmark.addTabs",
    "props.addProperty",
    "props.addTag",
    "spell.addWord",
    "spell.removeWord",
    "find.replace",
    "search.previewReplace",
    "search.replaceAll",
    "appearance.addSnippet",
    "editor.setIndentWidth",
    "app.setCommandRows",
    "recovery.setKeepDays",
    "recovery.setInterval",
    "files.setNewNoteName",
    "files.setConfigFolder",
    "templates.setDateFormat",
    "templates.setTimeFormat",
    "graph.setLocalDepth",
    "graph.addGroup",
    "media.goToPage",
    // The caret's picture, a width typed (its corner is dragged otherwise).
    "embed.resizeImage",
    "media.unlock",
    "media.find",
    "canvas.addLink",
    "file.saveAs",
    "vault.newFolder",
    // A file of the computer: the system's file dialog would fit better (to do; dropping the
    // file on the note works).
    "file.addAttachment",
];

/// Owner's request (2026-11-12): every command of the palette runs with a fitting interface.
/// It needs nothing; or the window asks with its own dialog or list (`Shows::Asks`,
/// `Shows::Picks`); or it is a setting whose options the palette lists as the settings do; or
/// one text the palette prompts for (`PALETTE_PROMPTS`). The commands a view drives (a card,
/// a bookmark, a property by its key) aren't listed (`not_in_palette`).
#[test]
fn every_palette_command_runs_with_a_fitting_interface() {
    let h = harness(Session::new(sample_document()));
    let app = h.state();
    let mut unfit = Vec::new();
    for spec in app.session.registry().all().iter().filter(|s| s.palette) {
        let needs = spec.shape.as_ref().is_some_and(|sh| sh.fields.iter().any(|f| f.required));
        let asks = matches!(spec.shows, Some(Shows::Asks(..) | Shows::Picks(..)));
        if needs && !asks && !PALETTE_PROMPTS.contains(&spec.id) && app.palette_choices(spec.id).is_none() {
            unfit.push(spec.id);
        }
    }
    assert!(unfit.is_empty(), "{} commands of the palette ask with a bare form:\n{}", unfit.len(), unfit.join("\n"));
}

/// Owner's request (2026-11-12): a setting chosen from the palette lists its options, as the
/// settings show them, and a heading level lists the levels; no form of parameters.
#[test]
fn the_palette_lists_a_settings_options_and_a_commands_choices() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("Use Light or Dark Mode");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let listed = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone());
    assert_eq!(listed, Some(vec!["Light".to_string(), "Dark".into(), "Adapt to system".into()]));
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("Dark");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.appearance.scheme_mode.as_str(), "dark");
    assert!(h.state().palette.is_none());
    let levels = h.state().palette_choices("format.heading").map(|c| c.options);
    assert_eq!(
        levels.as_ref().and_then(|o| o.first()).map(|(l, p)| (l.as_str(), p.clone())),
        Some(("Heading 1", json!({"level": 1})))
    );
}

/// A Hebrew line reads from the right: its first letter's caret is at the right, the end at
/// the left; a click left of its text puts the caret at its end; Arabic's too (owner's
/// request, 2026-11-20: right-to-left languages).
#[test]
fn a_right_to_left_line_shows_and_takes_clicks_from_the_right() {
    let doc = pyrite_engine::model::Document::from_text("שלום עולם\nسلام عليكم\nabc").unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "source"})).unwrap();
    let mut h = harness(s);
    h.run();
    let (ed, doc) = (&h.state().editor, &h.state().session.tab.doc);
    let he = |off: usize| ed.x_of(doc, 0, off).unwrap();
    let n = "שלום עולם".len();
    assert!(he(0) > he("ש".len()) && he("שלום ".len()) < he("שלום".len()) && he(n) < he(0), "from the right");
    let latin = ed.x_of(doc, 2, 0).unwrap();
    assert!(he(n) > latin + 100.0, "the line's end is far right of a Latin line's start: {} {latin}", he(n));
    let ar = |off: usize| ed.x_of(doc, 1, off).unwrap();
    assert!(ar(0) > ar("سلام".len()) && ar("سلام".len()) > ar("سلام عليكم".len()));
    // A click just right of the Hebrew line's last letter (its left end) puts the caret at
    // the end of the line.
    let y = h.state().editor.point_of(doc, pyrite_engine::model::Pos::new(0, n)).map(|p| p.y).unwrap();
    let x = he(n) + 1.0;
    click(&mut h, egui::pos2(x, y));
    assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(0, n));
}

#[test]
fn a_line_after_a_right_to_left_one_turns_its_box_but_code_and_tables_have_their_own_way() {
    // Obsidian 1.15.1: digits after a Hebrew line go right to left, a quote's bar and a list's
    // bullet on the right; a code block left to right; a table the way of its first cell.
    let text = "abc\n> 678\nשלום\n> 123\n- 45\n```\nא\n```\n| א | ב |\n|---|---|\n| 1 | 2 |";
    let doc = pyrite_engine::model::Document::from_text(text).unwrap();
    let mut h = harness(Session::new(doc));
    h.run();
    let (ed, doc) = (&h.state().editor, &h.state().session.tab.doc);
    let latin = ed.x_of(doc, 0, 0).unwrap();
    let (ltr_quote, _, _) = ed.text_band_of(1).unwrap();
    let (rtl_quote, _, _) = ed.text_band_of(3).unwrap();
    assert!(rtl_quote.left() < ltr_quote.left() && rtl_quote.right() < ltr_quote.right(), "the bar on the right");
    let bullet = ed.bullets_of(4).first().copied().unwrap();
    assert!(bullet.x > latin + 200.0, "the bullet on the right: {bullet:?}");
    assert!(ed.x_of(doc, 6, 0).unwrap() < latin + 50.0, "code from the left");
    let (head, _) = ed.table_cells(8).expect("the header");
    assert!(head.len() == 2 && head[0].left() > head[1].left(), "the first column at the right: {head:?}");
}

/// #34: a column marked `:--` sets a right-to-left cell at its left (HTML's `text-align:
/// left`); unmarked, `---`, the cell starts where its text does, at its right.
#[test]
fn a_left_aligned_column_keeps_a_right_to_left_cell_at_its_left() {
    let start_of_cell = |delimiter: &str| {
        let text = format!("| שלום עולם רב | x |\n|{delimiter}|---|\n| א | ב |");
        let doc = pyrite_engine::model::Document::from_text(&text).unwrap();
        let mut h = harness(Session::new(doc));
        h.run();
        let (ed, doc) = (&h.state().editor, &h.state().session.tab.doc);
        let (cells, _) = ed.table_cells(2).expect("the body row");
        let column = cells.iter().max_by(|a, b| a.left().total_cmp(&b.left())).copied().unwrap();
        // The cell's letter: its x against its column (the table goes right to left: the
        // first column is the one at the right).
        let x = ed.x_of(doc, 2, 2).unwrap();
        (x - column.left(), column.right() - x)
    };
    let (from_left, _) = start_of_cell(":--");
    assert!(from_left < 30.0, ":-- at the left: {from_left}");
    let (_, from_right) = start_of_cell("---");
    assert!(from_right < 30.0, "--- at the right: {from_right}");
}

#[test]
fn a_right_to_left_language_turns_the_window() {
    // Obsidian 1.15.1 in Arabic: the left panel and the ribbon on the right, the tabs from the
    // right, the note's lines still their own way.
    let shown = |lang: pyrite_i18n::Lang| {
        pyrite_i18n::set_language(lang);
        let doc = pyrite_engine::model::Document::from_text("abc").unwrap();
        let mut h = harness(Session::new(doc));
        h.run();
        let graph = h.get_by_label(pyrite_i18n::tr("Open Graph")).rect().center().x;
        let tab = h.get_by_label(pyrite_i18n::tr("Untitled")).rect().center().x;
        let (ed, doc) = (&h.state().editor, &h.state().session.tab.doc);
        let text = ed.x_of(doc, 0, 0).unwrap();
        pyrite_i18n::set_language(pyrite_i18n::Lang::En);
        (graph, tab, text)
    };
    let (graph, tab, text) = shown(pyrite_i18n::Lang::En);
    assert!(graph < 100.0 && tab < 450.0, "left to right: {graph} {tab}");
    let (graph_ar, tab_ar, text_ar) = shown(pyrite_i18n::Lang::Ar);
    assert!(graph_ar > 800.0, "the ribbon at the right: {graph_ar}");
    assert!(tab_ar > 450.0, "the tabs from the right: {tab_ar}");
    assert!(text_ar < tab_ar && (text_ar - text).abs() < 450.0, "a Latin line still from its left: {text_ar}");
}

#[test]
fn a_right_to_left_field_moves_its_caret_and_takes_clicks_the_way_it_shows() {
    let doc = pyrite_engine::model::Document::from_text("abc").unwrap();
    let mut h = harness(Session::new(doc));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("אבג");
    h.run();
    let caret = |h: &Harness<'static, App>| {
        let id = h.ctx.memory(|m| m.focused()).expect("the palette's field has the focus");
        let state = egui::text_edit::TextEditState::load(&h.ctx, id).expect("a text field");
        state.cursor.char_range().expect("a caret").primary.index.0
    };
    assert_eq!(caret(&h), 3);
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(caret(&h), 2, "Right goes back in the text, as it goes right on screen");
    // The text goes from the right: a click left of it puts the caret at its end.
    let field = h.get_by_role(egui::accesskit::Role::TextInput).rect();
    click(&mut h, egui::pos2(field.left() + 3.0, field.center().y));
    h.run();
    assert_eq!(caret(&h), 3, "the end of the text is at its left");
}

fn narrow_harness(s: Session) -> Harness<'static, App> {
    Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s),
    )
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

/// A list of commands in the settings (#35, M2, M4, M15): a row each, moved or removed; a
/// command added, found by its name.
#[test]
fn a_list_of_commands_is_ordered_from_the_settings() {
    let mut s = Session::new(sample_document());
    s.run("workspace.setPinnedCommands", &json!({"items": ["file.new", "graph.open"]})).unwrap();
    let mut h = harness(s);
    h.state_mut().run("workspace.setPinnedCommands", json!({}));
    h.run();
    let pinned = |h: &Harness<'static, App>| h.state().session.appearance.pinned_commands.clone();
    h.get_all_by_label("Move up").last().unwrap().click();
    h.run();
    assert_eq!(pinned(&h), ["graph.open", "file.new"]);
    h.get_all_by_label("Remove").next().unwrap().click();
    h.run();
    assert_eq!(pinned(&h), ["file.new"]);
    h.get_by_label("+ Add command…").click();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("open graph");
    h.run();
    // The ribbon has its button too: the settings' row is drawn over it.
    h.get_all_by_label("Open Graph").last().unwrap().click();
    h.run();
    assert_eq!(pinned(&h), ["file.new", "graph.open"]);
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

/// Every label the code gives a menu's command row (`menu::command(…, Some("…"))`) is in every
/// catalog: the engine's test sees the commands' own labels, not these (#35, M11: "Move file
/// to…", "Delete file" were left in English).
#[test]
fn every_menu_rows_label_is_translated() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sources = Vec::new();
    let mut dirs = vec![root.join("src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("tests.rs") {
                sources.push(std::fs::read_to_string(path).unwrap());
            }
        }
    }
    let mut labels = std::collections::BTreeSet::new();
    for text in &sources {
        for call in text.split("command(ui, look, s, ").chain(text.split("command_with(ui, look, s, ")).skip(1) {
            let call: String = call.chars().take(200).collect();
            let Some(rest) = call.split_once("Some(").map(|(_, r)| r.trim_start_matches("tr(")) else { continue };
            if let Some(label) = rest.strip_prefix('"').and_then(|r| r.split_once('"')).map(|(l, _)| l) {
                labels.insert(label.to_string());
            }
        }
    }
    assert!(labels.contains("Delete file"), "{labels:?}");
    let locales = root.join("../i18n/locales");
    for entry in std::fs::read_dir(locales).unwrap().flatten() {
        // A Windows checkout may turn the catalogs' lines into CRLF.
        let po = std::fs::read_to_string(entry.path()).unwrap().replace("\r\n", "\n");
        let missing: Vec<_> = labels.iter().filter(|l| !po.contains(&format!("\nmsgid \"{l}\"\n"))).collect();
        assert!(missing.is_empty(), "{:?}: {missing:?}", entry.path().file_name());
    }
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

/// #35, M11: a file's menu (a long press in the file explorer), as Obsidian's: its name, when
/// it was changed and made, and Make a copy among the rest.
#[test]
fn a_files_menu_shows_its_dates_and_makes_a_copy() {
    let (dir, s) = vault("file-menu");
    let mut h = harness(s);
    h.run();
    let row = top_most(&h, "A").rect().center();
    secondary_at(&mut h, row);
    for prefix in ["Last modified at ", "Created at "] {
        let by = egui_kittest::kittest::by().label_contains(prefix);
        assert!(h.query_all(by).next().is_some(), "{prefix}");
    }
    h.get_by_label("Make a copy").click();
    h.run();
    assert!(dir.join("A 1.md").is_file());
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

/// Where the system has no program to hand a file to nor a file manager (a phone, #32), the
/// menus and the palette leave out Open in Default App and Show in System Explorer.
#[test]
fn without_the_systems_programs_their_commands_are_left_out() {
    for apps in [true, false] {
        let (dir, mut s) = vault(if apps { "apps" } else { "no-apps" });
        s.system_apps = apps;
        let mut h = harness(s);
        h.run();
        let listed = !h.state().palette_commands("system explorer").is_empty();
        assert_eq!(listed, apps, "palette");
        h.get_by_label("A").click_secondary();
        h.run();
        assert_eq!(h.query_by_label("Open in default app").is_some(), apps, "menu");
        assert_eq!(h.query_by_label("Show in system explorer").is_some(), apps, "menu");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Where the system lets no app start programs (iOS), the palette leaves out Open Terminal; a
/// computer's palette offers it.
#[test]
fn without_the_systems_programs_there_is_no_terminal_in_the_palette() {
    for terminal in [true, false] {
        let (dir, mut s) = vault(if terminal { "terminal" } else { "no-terminal" });
        s.terminal = terminal;
        let mut h = harness(s);
        h.run();
        let listed = h.state().palette_commands("open terminal").iter().any(|c| c.id == "terminal.open");
        assert_eq!(listed, terminal, "palette");
        let _ = std::fs::remove_dir_all(&dir);
    }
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

/// The note shown (another tab, a file opened) scrolls the file explorer to its row (owner's
/// request, 2026-11-14), about a third of the way down, without switching the left sidebar to
/// the explorer; switched to it later, the row is there.
#[test]
fn the_explorer_follows_the_note_shown_without_taking_the_sidebar() {
    let (dir, mut s) = vault("follow");
    for i in 0..80 {
        std::fs::write(dir.join(format!("N{i:02}.md")), "x\n").unwrap();
    }
    s.run("vault.refresh", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    // The explorer's row (the tab has the same name, in the title bar).
    let row = |h: &Harness<'_, App>, name: &str| {
        h.query_all_by_label(name).map(|n| n.rect()).find(|r| r.left() < 260.0 && r.top() > 60.0)
    };
    let panel = h.get_by_label("A").rect();
    let (top, bottom) = (panel.top(), 600.0 - 30.0);
    assert!(row(&h, "N70").is_none_or(|r| r.top() > bottom), "out of view at first");
    h.state_mut().run("file.open", json!({"path": "N70.md"}));
    h.run();
    let r = row(&h, "N70").expect("drawn");
    assert!(r.top() > top && r.bottom() < bottom, "in view: {r:?}");
    let third = top + (bottom - top) / 3.0;
    assert!((r.center().y - third).abs() < 60.0, "a third of the way down: {r:?}");

    // Another view in the sidebar: it stays; the explorer follows when it comes back.
    h.state_mut().run("workspace.showSearch", json!({}));
    h.run();
    h.state_mut().run("file.open", json!({"path": "N05.md"}));
    h.run();
    assert_eq!(h.state().session.workspace.left_view, pyrite_engine::LeftView::Search);
    h.state_mut().run("workspace.showFiles", json!({}));
    h.run();
    let r = row(&h, "N05").expect("drawn");
    assert!(r.top() > top && r.bottom() < bottom, "in view: {r:?}");

    // A row in view, clicked: the list doesn't move under the finger.
    let near = row(&h, "N08").expect("in view");
    h.get_all_by_label("N08").find(|n| n.rect() == near).unwrap().click();
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("N08.md")));
    assert_eq!(row(&h, "N08"), Some(near), "where it was");
    let _ = std::fs::remove_dir_all(&dir);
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

/// A touch on the note asks for the soft keyboard again (Back may have hidden it), but not
/// when it shows: asked off and on, it would hide and show, the window jumping (#32).
#[test]
fn a_touch_asks_for_the_keyboard_again_only_when_it_is_hidden() {
    let (dir, mut s) = vault("touch-again");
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
    let note = h.state().editor.lines.first().map(|l| l.screen_rect().center()).unwrap();
    // Whether a frame of the touch asked for the keyboard off and on.
    let touch = |h: &mut Harness<'_, App>| {
        h.hover_at(note);
        let mut again = false;
        // Pressed, released, then the frame after.
        for pressed in [Some(true), Some(false), None] {
            if let Some(pressed) = pressed {
                let button = egui::PointerButton::Primary;
                h.event(egui::Event::PointerButton { pos: note, button, pressed, modifiers: Modifiers::NONE });
            }
            h.step();
            again |= h.output().platform_output.ime.as_ref().is_some_and(|i| i.should_interrupt_composition);
        }
        again
    };
    assert!(touch(&mut h), "hidden: asked again");
    h.run();
    h.state_mut().soft_keyboard_shown(true);
    assert!(!touch(&mut h), "shown: left as it is");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A touch screen (#32): the note opened shows without the soft keyboard; touching it asks
/// for the keyboard.
#[test]
fn on_a_touch_screen_the_keyboard_waits_for_a_touch_on_the_note() {
    let (dir, mut s) = vault("touch");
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
    assert!(h.output().platform_output.ime.is_none());
    let note = h.state().editor.lines.first().map(|l| l.screen_rect().center()).unwrap();
    h.hover_at(note);
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: note,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run();
    assert!(h.output().platform_output.ime.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Obsidian's mobile commands (#35, M40): Toggle Keyboard shows the phone's keyboard over the
/// note, and hides it; Focus on Editor takes the keyboard back from a panel's field. Toggle
/// Keyboard is a phone's only.
#[test]
fn the_keyboard_is_toggled_and_the_editor_focused() {
    let (dir, mut s) = vault("toggle-keyboard");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.soft_keyboard = true;
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    assert!(h.output().platform_output.ime.is_none());
    h.state_mut().run("workspace.toggleKeyboard", json!({}));
    h.run();
    assert!(h.output().platform_output.ime.is_some(), "shown");
    h.state_mut().soft_keyboard_shown(true);
    h.state_mut().run("workspace.toggleKeyboard", json!({}));
    h.run();
    assert!(h.output().platform_output.ime.is_none(), "hidden");
    h.state_mut().soft_keyboard_shown(false);
    // A field has the keyboard: Focus on Editor gives it to the note.
    h.state_mut().run("find.find", json!({}));
    h.run();
    h.run();
    assert!(h.ctx.memory(|m| m.focused().is_some()), "the search field has it");
    h.state_mut().run("workspace.focusEditor", json!({}));
    h.run();
    h.run();
    assert!(h.ctx.memory(|m| m.focused().is_none()));
    assert!(h.output().platform_output.ime.is_some());
    // A computer has no keyboard on its screen to toggle.
    h.state_mut().session.soft_keyboard = false;
    assert!(!h.state().palette_commands("keyboard").iter().any(|c| c.id == "workspace.toggleKeyboard"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The suggestions open for what is typed, not where the caret lands: at the end of a line
/// ending with `/b` or `[[`, Down goes to the next line and Enter breaks the line (owner's bug
/// of 2026-11-13).
#[test]
fn the_suggestions_wait_for_typing() {
    for text in ["voir /b\nsuite", "un [[\nsuite"] {
        let mut s = Session::new(pyrite_engine::model::Document::from_text(text).unwrap());
        let len = s.tab.doc.block(0).map_or(0, |b| b.text.len());
        s.run("select.set", &json!({"anchor": {"block": 0, "off": len}})).unwrap();
        let mut h = harness(s);
        h.run();
        assert!(!h.state().suggest.is_open(), "{text:?}");
        h.key_press(Key::ArrowDown);
        h.run();
        assert_eq!(h.state().session.tab.sel.focus.block, 1, "{text:?}");
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().session.tab.doc.blocks.len(), 3, "{text:?}");
    }
    // Typed, the list opens and keeps its keys.
    let mut h = typing_in("voir ");
    h.event(egui::Event::Text("/b".into()));
    h.run();
    assert!(h.state().suggest.is_open());
    h.key_press(Key::Backspace);
    h.run();
    assert!(h.state().suggest.is_open(), "Backspace keeps it while the slash stays");
}

/// The ribbon shows the buttons the user keeps, and none when it is hidden.
#[test]
fn the_ribbon_shows_the_buttons_kept() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    let count = |h: &Harness<'static, App>, label: &str| {
        h.query_all_by_label(label).filter(|n| n.rect().left() < 60.0 && n.rect().top() > 30.0).count()
    };
    assert_eq!(count(&h, "Open Command Palette"), 1);
    h.state_mut()
        .session
        .run("appearance.setRibbon", &json!({"button": "workspace.commandPalette", "shown": false}))
        .unwrap();
    h.run();
    assert_eq!(count(&h, "Open Command Palette"), 0);
    assert_eq!(count(&h, "Redo"), 1);
    h.state_mut().session.run("appearance.setRibbon", &json!({"visible": false})).unwrap();
    h.run();
    assert_eq!(count(&h, "Redo"), 0);
}

/// A canvas showing the note is among its backlinks, by its name; a click opens the board.
#[test]
fn a_canvas_is_among_the_backlinks() {
    let dir = temp_root().join(format!("pyrite-ui-canvas-backlinks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Target.md"), "the target").unwrap();
    let card = r#"{"id": "f1", "type": "file", "file": "Target.md", "x": 0, "y": 0, "width": 100, "height": 60}"#;
    std::fs::write(dir.join("Board.canvas"), format!(r#"{{"nodes": [{card}], "edges": []}}"#)).unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Target.md"})).unwrap();
    s.run("link.setBacklinksInDocument", &json!({"value": true})).unwrap();
    let mut h = harness(s);
    h.run();
    h.run();
    h.get_all_by_label("Board").last().expect("the board's row").click();
    h.run();
    assert!(h.state().session.tab.canvas.is_some(), "the board opened");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A note presented: its slide over the window, the arrows' keys and the buttons turn the
/// pages, Escape ends; the note's keys don't reach it meanwhile.
#[test]
fn a_presentation_turns_its_pages_and_ends() {
    let mut s = Session::new(sample_document());
    s.tab.doc = pyrite_engine::model::Document::from_text("# One\n---\n# Two\n---\n# Three").unwrap();
    s.run("slides.start", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let slide = |h: &Harness<'static, App>| h.state().session.presentation.as_ref().map(|p| p.index);
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(slide(&h), Some(1));
    h.get_by_label("Next Slide").click();
    h.run();
    assert_eq!(slide(&h), Some(2));
    h.key_press(Key::Home);
    h.run();
    assert_eq!(slide(&h), Some(0));
    assert!(!h.state().session.tab.dirty, "the note is untouched");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(slide(&h), None);
}

/// A property's value written as a Markdown link (Obsidian 1.11) opens its note, as a
/// wikilink does.
#[test]
fn a_markdown_link_in_a_property_opens_its_note() {
    let dir = temp_root().join(format!("pyrite-ui-props-mdlink-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("B.md"), "b").unwrap();
    std::fs::write(dir.join("A.md"), "---\nsee: \"[the other](B.md)\"\n---\nbody\n").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_label("Open link").click();
    h.run();
    assert_eq!(h.state().session.tab.path.as_deref().and_then(|p| p.file_name()?.to_str()), Some("B.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A picture's corner dragged in a note being edited makes it wider: the width goes into the
/// embed when the button is let go.
#[test]
fn a_pictures_corner_dragged_resizes_it() {
    let (dir, mut s) = vault("resize-picture");
    let img = image::RgbaImage::from_pixel(200, 100, image::Rgba([30, 120, 200, 255]));
    img.save(dir.join("blue.png")).unwrap();
    std::fs::write(dir.join("Host.md"), "top\n![[blue.png]]\nend").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Host.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let picture = h.state().editor.embed_rect(1).expect("the picture");
    let from = picture.right_bottom() - egui::vec2(4.0, 4.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(from));
    h.run();
    h.event(button(from, true));
    h.run();
    let to = from + egui::vec2(-80.0, 0.0);
    for i in 1..=4 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
        h.run();
    }
    h.event(button(to, false));
    h.run();
    h.run();
    let text = h.state().session.tab.doc.block(1).map(|b| b.text.clone());
    assert_eq!(text.as_deref(), Some("![[blue.png|120]]"));
    assert_eq!(h.state().editor.embed_rect(1).map(|r| r.width().round()), Some(120.0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Open a File from Outside the Vault, from the palette: the system's file dialog asks, the
/// file it gives opens in a tab; cancelled, nothing happens.
#[test]
fn a_file_from_outside_opens_through_the_system_dialog() {
    let (dir, s) = vault("outside-dialog");
    let mut h = harness(s);
    h.state_mut().pick_file = Some(|_| None);
    h.state_mut().run("file.openOutside", json!({}));
    for _ in 0..100 {
        h.step();
        if h.state().picking_file.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(h.state().session.tab_is_empty(), "cancelled: nothing opened");
    h.state_mut().pick_file = Some(|_| {
        let file = temp_root().join(format!("pyrite-ui-outside-{}.md", std::process::id()));
        std::fs::write(&file, "from elsewhere").unwrap();
        Some(file)
    });
    h.state_mut().run("file.openOutside", json!({}));
    for _ in 0..100 {
        h.step();
        if h.state().picking_file.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    let path = h.state().session.tab.path.clone().expect("the file opened");
    assert!(path.to_string_lossy().contains("pyrite-ui-outside"), "{path:?}");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Window Frame Style: the system's frame takes the window's buttons out of the title bar
/// and asks the window for its decorations; Pyrite's title bar puts them back.
#[test]
fn the_window_frame_follows_the_setting() {
    let mut h = harness(Session::new(sample_document()));
    h.state_mut().own_frame = true;
    h.state_mut().frameless = true;
    h.run();
    assert!(h.query_by_label("Minimize Window").is_some());
    h.state_mut().session.run("appearance.setFrame", &json!({"style": "native"})).unwrap();
    h.run();
    assert!(!h.state().frameless);
    assert!(h.query_by_label("Minimize Window").is_none(), "the system's frame has them");
    h.state_mut().session.run("appearance.setFrame", &json!({})).unwrap();
    h.run();
    assert!(h.state().frameless && h.query_by_label("Minimize Window").is_some());
}

/// Custom app icon: the desktop window takes the vault's picture chosen, then Pyrite's again.
#[test]
fn the_window_takes_the_custom_icon() {
    let (dir, s) = vault("app-icon");
    image::RgbaImage::from_pixel(32, 32, image::Rgba([10, 200, 90, 255])).save(dir.join("logo.png")).unwrap();
    let mut h = harness(s);
    h.state_mut().own_frame = true;
    h.run();
    assert_eq!(h.state().icon_shown, Some(None));
    h.state_mut().session.run("appearance.setAppIcon", &json!({"path": "logo.png"})).unwrap();
    h.run();
    assert_eq!(h.state().icon_shown, Some(Some("logo.png".to_string())));
    h.state_mut().session.run("appearance.setAppIcon", &json!({"path": ""})).unwrap();
    h.run();
    assert_eq!(h.state().icon_shown, Some(None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A core plugin turned off takes its ribbon button away, as in Obsidian (#35, M41); on again,
/// the button is back and works.
#[test]
fn a_core_plugin_turned_off_turns_its_buttons_off() {
    let (dir, mut s) = vault("core-plugin-off");
    s.run("plugins.setCorePlugin", &json!({"plugin": "canvas", "on": false})).unwrap();
    let mut h = harness(s);
    h.run();
    let in_ribbon = |h: &Harness<'static, App>| h.query_all_by_label("New Canvas").any(|n| n.rect().left() < 60.0);
    let click = |h: &mut Harness<'static, App>| {
        h.get_all_by_label("New Canvas").find(|n| n.rect().left() < 60.0).expect("the ribbon's button").click();
    };
    assert!(!in_ribbon(&h), "off: not in the ribbon");
    h.state_mut().session.run("plugins.setCorePlugin", &json!({"plugin": "canvas"})).unwrap();
    h.run();
    click(&mut h);
    h.run();
    assert!(h.state().session.tab.canvas.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tab moved to a window of its own: the window shows it with its tab bar, the main window
/// keeps the others; going to a tab of either window makes it active, a click too; the
/// window closed, its tab comes back to the main window.
#[test]
fn a_tab_goes_to_a_window_of_its_own() {
    let (dir, s) = open_tabs("windows", &["WinA", "WinB"]);
    let mut h = harness(s);
    h.run();
    h.state_mut().session.run("workspace.moveToWindow", &json!({})).unwrap();
    h.run();
    h.run();
    let window = h.state().session.active_window();
    assert_ne!(window, pyrite_engine::windows::MAIN);
    let main = h.state().main_panes().order();
    let win_b = h.state().session.tab_id();
    assert!(!main.contains(&win_b), "WinB left the main window");
    // Each window paints its tab: WinA in the main title bar, WinB in its own window's bar.
    assert!(h.query_by_label("Close WinA").is_some());
    assert!(h.query_by_label("Close WinB").is_some());
    // (Drawn inside the main window here, the other window covers its title bar.)
    h.state_mut().session.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    h.run();
    assert_eq!(h.state().session.active_window(), pyrite_engine::windows::MAIN);
    assert_ne!(h.state().session.tab_id(), win_b);
    top_most(&h, "WinB").click();
    h.run();
    assert_eq!((h.state().session.active_window(), h.state().session.tab_id()), (window, win_b));
    h.state_mut().session.run("workspace.closeWindow", &json!({})).unwrap();
    h.run();
    assert!(h.state().session.other_windows().is_empty());
    assert_eq!(h.state().main_panes().order().len(), 2);
    assert_eq!(h.state().session.tab_id(), win_b, "the active tab stays active");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a test's player was asked, and what it says it hears.
#[derive(Default)]
struct FakePlayer {
    asked: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl crate::sound::Player for FakePlayer {
    fn play(&mut self, file: &std::path::Path, from: f64) -> Result<(), String> {
        let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.asked.borrow_mut().push(format!("play {name} {from}"));
        Ok(())
    }
    fn pause(&mut self) {
        self.asked.borrow_mut().push("pause".into());
    }
    fn resume(&mut self) {
        self.asked.borrow_mut().push("resume".into());
    }
    fn seek(&mut self, at: f64) -> Result<(), String> {
        self.asked.borrow_mut().push(format!("seek {}", at.round()));
        Ok(())
    }
    fn stop(&mut self) {
        self.asked.borrow_mut().push("stop".into());
    }
    fn heard(&mut self) -> pyrite_engine::sound::Heard {
        pyrite_engine::sound::Heard { at: 5.0, duration: Some(40.0), ..Default::default() }
    }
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

/// A player of videos: each picture a 4×2 red image.
struct FakeFilm {
    asked: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl crate::sound::Player for FakeFilm {
    fn play(&mut self, file: &std::path::Path, _: f64) -> Result<(), String> {
        let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.asked.borrow_mut().push(format!("play {name}"));
        Ok(())
    }
    fn pause(&mut self) {
        self.asked.borrow_mut().push("pause".into());
    }
    fn resume(&mut self) {}
    fn seek(&mut self, _: f64) -> Result<(), String> {
        Ok(())
    }
    fn stop(&mut self) {}
    fn heard(&mut self) -> pyrite_engine::sound::Heard {
        pyrite_engine::sound::Heard { at: 1.0, duration: Some(8.0), ..Default::default() }
    }
    fn picture(&mut self) -> Option<egui::ColorImage> {
        Some(egui::ColorImage::new([4, 2], vec![egui::Color32::RED; 8]))
    }
}

/// A video embedded in a note shows a screen over its bar: a click on the screen plays it and
/// its pictures show there; another click pauses it. Its tab shows the same.
#[test]
fn a_video_in_a_note_plays_on_its_screen() {
    let dir = temp_root().join(format!("pyrite-ui-video-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("trip.mp4"), b"....ftyp").unwrap();
    std::fs::write(dir.join("Trip.md"), "# Trip\n\n![[trip.mp4]]\n\nafter\n").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Trip.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}})).unwrap();
    let mut h = harness(s);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    h.state_mut().player = Some(Box::new(FakeFilm { asked: asked.clone() }));
    h.run();
    assert_eq!(h.state().editor.embeds_of(2).0.first().map(|x| x.0), Some("video"));
    let r = h.state().editor.embed_rect(2).expect("the video");
    assert!(r.width() <= crate::sound::MAX_VIDEO_WIDTH);
    assert!(r.height() > r.width() * 0.5, "a 16:9 screen over the bar");
    tap(&mut h, r.center() - egui::vec2(0.0, 20.0));
    h.run_steps(3);
    assert!(h.state().session.sound.playing);
    let file = h.state().session.sound.file.clone().unwrap();
    assert!(crate::sound::picture_of(&h.ctx, &file).is_some(), "its picture, shown");
    tap(&mut h, r.center() - egui::vec2(0.0, 20.0));
    h.run_steps(3);
    assert!(!h.state().session.sound.playing);
    assert_eq!(asked.borrow().clone(), ["play trip.mp4", "pause"]);
    h.state_mut().run("file.open", json!({"path": "trip.mp4"}));
    h.run_steps(3);
    assert!(h.query_by_label("Play or Pause Video").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recorder that writes a few bytes and says how long it has recorded.
struct FakeRecorder {
    asked: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl crate::record::Recorder for FakeRecorder {
    fn start(&mut self, file: &std::path::Path) -> Result<(), String> {
        std::fs::write(file, b"RIFF").map_err(|e| e.to_string())?;
        self.asked.borrow_mut().push("start".into());
        Ok(())
    }
    fn stop(&mut self) -> Result<(), String> {
        self.asked.borrow_mut().push("stop".into());
        Ok(())
    }
    fn captured(&mut self) -> pyrite_engine::recorder::Captured {
        pyrite_engine::recorder::Captured { seconds: 75.0, error: None }
    }
}

/// The audio recorder: the status bar shows the time while it records, a click there stops it
/// and the recording is embedded in the note. Without a recorder, the window says so.
#[test]
fn a_recording_shows_in_the_status_bar_and_lands_in_the_note() {
    let dir = temp_root().join(format!("pyrite-ui-record-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Memo.md"), "Memo").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Memo.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    h.state_mut().recorder = Some(Box::new(FakeRecorder { asked: asked.clone() }));
    h.state_mut().run("audio.toggleRecording", json!({}));
    h.run_steps(3);
    assert!(h.state().session.recorder.recording);
    let label = h.get_by_label("Recording 1:15");
    let at = label.rect().center();
    tap(&mut h, at);
    h.run();
    assert!(!h.state().session.recorder.recording);
    assert_eq!(asked.borrow().clone(), ["start", "stop"]);
    let text = h.state().session.tab.doc.plain_text();
    assert!(text.starts_with("Memo![[Recording ") && text.ends_with(".wav]]"), "{text}");
    assert!(h.query_by_label("Recording 1:15").is_none(), "the status bar no longer says it");
    // Without a recorder: why it doesn't record.
    h.state_mut().recorder = None;
    h.state_mut().run("audio.toggleRecording", json!({}));
    h.run();
    assert!(!h.state().session.recorder.recording);
    assert_eq!(h.state().session.recorder.error.as_deref(), Some("This window can't record sound"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A sound embedded in a note shows its bar: its button plays and pauses it, a click on its
/// track moves through it; its tab has the same bar. Without a player, the bar says so.
#[test]
fn a_sound_in_a_note_plays_from_its_bar() {
    let dir = temp_root().join(format!("pyrite-ui-sound-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("memo.mp3"), b"ID3").unwrap();
    std::fs::write(dir.join("Talk.md"), "# Talk\n\n![[memo.mp3]]\n\nafter\n").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Talk.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}})).unwrap();
    let mut h = harness(s);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    h.state_mut().player = Some(Box::new(FakePlayer { asked: asked.clone() }));
    h.run();
    assert_eq!(h.state().editor.embeds_of(2).0.first().map(|x| x.0), Some("audio"));
    let bar = h.state().editor.embed_rect(2).expect("the bar");
    assert!(bar.width() <= crate::sound::MAX_WIDTH && (bar.height() - crate::sound::HEIGHT).abs() < 0.5);
    // The button, on the left.
    tap(&mut h, bar.left_center() + egui::vec2(24.0, 0.0));
    h.run_steps(3);
    assert!(h.state().session.sound.playing);
    assert_eq!(h.state().session.sound.duration, Some(40.0), "what the player hears");
    // Half way along the track: to the middle of the sound.
    let bar = h.state().editor.embed_rect(2).unwrap();
    tap(&mut h, egui::pos2(bar.right() - 20.0, bar.center().y));
    h.run_steps(3);
    tap(&mut h, bar.left_center() + egui::vec2(24.0, 0.0));
    h.run();
    assert!(!h.state().session.sound.playing);
    let asked: Vec<String> = asked.borrow().clone();
    assert_eq!(asked.first().map(String::as_str), Some("play memo.mp3 0"));
    assert!(asked.iter().any(|a| a.starts_with("seek ")), "{asked:?}");
    assert_eq!(asked.last().map(String::as_str), Some("pause"));
    // Its tab: the same bar.
    h.state_mut().run("file.open", json!({"path": "memo.mp3"}));
    h.run();
    assert!(h.query_by_label("Play or Pause Sound").is_some());
    // Without a player: why it doesn't play.
    h.state_mut().player = None;
    h.state_mut().run("embed.audio", json!({"action": "play"}));
    h.run();
    assert_eq!(h.state().session.sound.error.as_deref(), Some("This window can't play sounds"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A server on this machine answering every request with `body` (a PNG): what the internet
/// would serve, without leaving it. Its address.
fn picture_server(body: Vec<u8>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().take(4) {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    format!("http://{addr}")
}

/// A note with a picture from the internet: its address in its place and a banner asking
/// first; Show them loads it (from a server on this machine); the setting's Never keeps it out.
#[test]
fn a_picture_from_the_internet_loads_after_the_banner() {
    let dir = temp_root().join(format!("pyrite-ui-remote-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(40, 20, image::Rgba([10, 120, 200, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let server = picture_server(png);
    std::fs::write(dir.join("Web.md"), format!("# Web\n\n![]({server}/blue.png)\n\nafter\n")).unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Web.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    assert_eq!(h.state().editor.embeds_of(2).0.first().map(|x| x.0), Some("remote"), "its address, not loaded");
    h.get_by_label("Show them").click();
    h.run();
    assert!(h.query_by_label("Show them").is_none(), "the banner goes");
    // Fetched on another thread.
    for _ in 0..200 {
        if h.state().editor.embeds_of(2).0.first().map(|x| x.0) == Some("image") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    assert_eq!(h.state().editor.embeds_of(2).0.first().map(|x| x.0), Some("image"));
    // Never: not even the banner.
    h.state_mut().run("embed.setRemotePictures", json!({"value": "never"}));
    h.run();
    assert_eq!(h.state().editor.embeds_of(2).0.first().map(|x| x.0), Some("remote"));
    assert!(h.query_by_label("Show them").is_none());
    h.state_mut().run("embed.setRemotePictures", json!({"value": "ask"}));
    h.state_mut().session.remote_shown.clear();
    h.run();
    h.get_by_label("Always for this vault").click();
    h.run();
    assert_eq!(h.state().session.options.remote_pictures, pyrite_engine::remote::RemotePictures::Always);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A base's map view: its notes with a place as pins on the bundled world map; a click on a
/// pin opens its note; the zoom buttons zoom.
#[test]
fn a_base_shows_its_notes_on_a_map_and_a_pin_opens_its_note() {
    let dir = temp_root().join(format!("pyrite-ui-map-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (n, c) in [("Paris", "48.85, 2.35"), ("Tokyo", "35.68, 139.69"), ("Nowhere", "")] {
        let front = if c.is_empty() { String::new() } else { format!("---\ncoordinates: [{c}]\n---\n") };
        std::fs::write(dir.join(format!("{n}.md")), format!("{front}# {n}\n")).unwrap();
    }
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("bases.new", &json!({"name": "Places", "folder": ""})).unwrap();
    s.run("bases.viewMap", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let (pins, zoom) = h.state().base_view.map.shown();
    let mut files: Vec<String> = pins.iter().map(|(f, _)| f.clone()).collect();
    files.sort();
    assert_eq!(files, ["Paris.md", "Tokyo.md"], "both in view at first");
    let paris = pins.iter().find(|(f, _)| f == "Paris.md").map(|(_, p)| *p).unwrap();
    let tokyo = pins.iter().find(|(f, _)| f == "Tokyo.md").map(|(_, p)| *p).unwrap();
    assert!(paris.x < tokyo.x && paris.y < tokyo.y, "Paris west and north of Tokyo");
    h.get_by_label("Zoom In").click();
    h.run();
    assert!(h.state().base_view.map.shown().1 > zoom);
    h.get_by_label("Zoom Out").click();
    h.run();
    let paris = h.state().base_view.map.shown().0.iter().find(|(f, _)| f == "Paris.md").map(|(_, p)| *p);
    click(&mut h, paris.expect("Paris back in view"));
    h.run();
    let open = h.state().session.tab.path.clone().unwrap();
    assert!(open.ends_with("Paris.md"), "{open:?}");
    let _ = std::fs::remove_dir_all(&dir);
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

/// The Quick Switcher, as Obsidian's on a phone (#35, M14): a name no note has offers a last
/// row that creates it (in the folder typed before a `/`), the only row Enter takes; a name
/// that exists doesn't.
#[test]
fn the_quick_switcher_creates_a_note_it_doesnt_find() {
    let (dir, s) = vault("switcher-create");
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("A");
    h.run();
    assert!(h.query_by_label("Create A").is_none(), "A exists");
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("lbum/Idea");
    h.run();
    h.get_by_label("Create Idea");
    h.key_press(Key::Enter);
    h.run();
    assert!(dir.join("Album/Idea.md").is_file());
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Album/Idea.md")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Quick Switcher lists the names links give that no note has (#35, M16, Show existing only
/// off), as Obsidian: picked, the note is made; a picture shows with its own icon.
#[test]
fn the_quick_switcher_offers_a_linked_name_not_created() {
    let (dir, mut s) = vault("switcher-unresolved");
    std::fs::write(dir.join("Links.md"), "[[Zebra crossing]]").unwrap();
    std::fs::write(dir.join("zebra.png"), "").unwrap();
    s.run("vault.open", &json!({"path": dir})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("zebra");
    h.run();
    // The picture: in the file explorer, and in the Quick Switcher.
    assert_eq!(h.query_all_by_label("zebra.png").count(), 2);
    assert!(h.query_by_label("Create zebra").is_some(), "the name typed is still offered");
    h.get_by_label("Zebra crossing").click();
    h.run();
    assert!(dir.join("Zebra crossing.md").is_file());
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

/// Moving a file (the owner's request, 2026-11-24): the arrows write the folder reached in the
/// field, the list staying as it was; typed on, a folder the vault hasn't is a last row that
/// asks before creating it, showing it whole and what moves; Escape goes back to the field,
/// Enter creates it and moves the file into it.
#[test]
fn moving_a_file_creates_the_folder_typed_once_confirmed() {
    let (dir, mut s) = vault("move-new-folder");
    std::fs::create_dir_all(dir.join("01_projets")).unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().ask_move(dir.join("A.md").display().to_string());
    h.run();
    let folders = |h: &Harness<'_, App>| {
        h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone()).unwrap_or_default()
    };
    let at = folders(&h).iter().position(|f| f == "01_projets").expect("listed");
    for _ in 0..at {
        h.key_press(Key::ArrowDown);
        h.run();
    }
    let query = |h: &Harness<'_, App>| h.state().palette.as_ref().map(|p| p.query.clone());
    assert_eq!(query(&h).as_deref(), Some("01_projets/"));
    assert!(h.query_all_by_label("sub").count() >= 2, "the list as it was (and the explorer)");
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("mon-nouveau-projet");
    h.run();
    assert_eq!(query(&h).as_deref(), Some("01_projets/mon-nouveau-projet"));
    h.get_by_label("Create folder 01_projets/mon-nouveau-projet/");
    h.key_press(Key::Enter);
    h.run();
    h.get_by_label("Create this folder and move A.md into it?");
    h.get_by_label("01_projets/mon-nouveau-projet/");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(query(&h).as_deref(), Some("01_projets/mon-nouveau-projet"), "back to the field");
    assert!(!dir.join("01_projets/mon-nouveau-projet").exists());
    h.key_press(Key::Enter);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(dir.join("01_projets/mon-nouveau-projet/A.md").is_file());
    assert!(h.state().palette.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// New folder, as Obsidian's (the owner's request, 2026-11-24): made at once as "Untitled",
/// its name edited in its row, selected whole; Enter renames it, Escape keeps its name.
#[test]
fn a_new_folder_is_named_in_its_row() {
    let (dir, s) = vault("new-folder");
    let mut h = harness(s);
    h.run();
    h.get_by_label("New folder").click();
    h.run();
    assert!(dir.join("Untitled").is_dir(), "made at once");
    let field = h.get_by_role(egui::accesskit::Role::TextInput);
    assert!(field.is_focused());
    assert_eq!(field.value().as_deref(), Some("Untitled"));
    // Typed to whatever has the keyboard: the field took it.
    h.event(egui::Event::Text("Projet".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(dir.join("Projet").is_dir() && !dir.join("Untitled").exists());
    assert!(h.query_by_role(egui::accesskit::Role::TextInput).is_none(), "named");

    h.get_by_label("New folder").click();
    h.run();
    h.event(egui::Event::Text("Autre".into()));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(dir.join("Untitled").is_dir() && !dir.join("Autre").exists(), "Escape keeps its name");
    assert!(h.query_by_role(egui::accesskit::Role::TextInput).is_none(), "and ends the editing");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Found on a phone (2026-12-15): a vault whose files Android refused until the access to all
/// files came was only listed again then; its settings and saved tabs, never read, were later
/// written over. Given the access, the window reloads the vault: its tabs come back.
#[cfg(unix)]
#[test]
fn the_access_to_all_files_given_brings_the_vaults_tabs_back() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_root().join(format!("pyrite-ui-access-tabs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".pyrite")).unwrap();
    std::fs::write(dir.join("A.md"), "# A\nalpha\n").unwrap();
    let file = dir.join(".pyrite/workspace.json");
    std::fs::write(&file, r#"{"tabs": [{"path": "A.md"}], "active": 0}"#).unwrap();
    let mode = |m| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if std::fs::read(&file).is_ok() {
        // Run as root: nothing is refused.
        mode(0o644);
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.remember_workspace();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen().own_folders(vec![temp_root().join("pyrite-app-own")]),
    );
    h.state_mut().files_access_granted(false);
    h.run();
    assert!(h.state().session.tab_is_empty());
    mode(0o644);
    h.state_mut().files_access_granted(true);
    h.run();
    let titles: Vec<String> = h.state().session.tabs().into_iter().map(|t| t.title).collect();
    assert_eq!(titles, ["A"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A phone's vault in the device's storage (#35, M35): without the system's access to all
/// files the window asks for it, says why, and Allow… asks the app to open the system's
/// setting; given, it doesn't ask any more. A vault in the app's own folders needs none.
#[test]
fn a_vault_outside_the_apps_folders_asks_for_access_to_all_files() {
    let (dir, s) = vault("files-access");
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen().own_folders(vec![temp_root().join("pyrite-app-own")]),
    );
    h.run();
    assert!(h.query_by_label("Access to your files").is_none(), "not told yet");
    h.state_mut().files_access_granted(false);
    h.run();
    h.get_by_label("Access to your files");
    h.get_by_label("Allow…").click();
    h.run();
    assert!(h.state_mut().take_files_access_request());
    assert!(!h.state_mut().take_files_access_request(), "once");
    h.state_mut().files_access_granted(true);
    h.run();
    assert!(h.query_by_label("Access to your files").is_none());

    // The app's own vault.
    let (dir2, s) = vault("files-access-own");
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen().own_folders(vec![dir2.clone()]),
    );
    h.state_mut().files_access_granted(false);
    h.run();
    assert!(h.query_by_label("Access to your files").is_none());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

/// On a phone (#35), the note pulled down opens the palette (the quick action) while the
/// keyboard shows: only the palette's field asks for the keyboard, at every frame, without
/// interrupting it (taking the focus again at every frame made the keyboard come and go).
#[test]
fn the_palette_over_a_touched_note_alone_asks_for_the_keyboard() {
    let (dir, mut s) = vault("pull-keyboard");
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
    // The note touched: it asks for the keyboard.
    let line = h.state().editor.lines.first().map(|l| l.screen_rect()).expect("laid out");
    let at = line.center();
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
    let note = h.output().platform_output.ime.map(|i| i.rect).expect("the note asks");
    h.state_mut().soft_keyboard_shown(true);
    pull(&mut h, egui::pos2(200.0, 300.0), 120.0);
    assert!(h.state().palette.is_some());
    h.step();
    let mut asked = Vec::new();
    for _ in 0..4 {
        h.step();
        asked.push(h.output().platform_output.ime.map(|i| (i.rect, i.should_interrupt_composition)));
    }
    // The same field's, never interrupted again (a phone hides its keyboard and shows it again
    // when interrupted).
    assert!(
        asked.iter().all(|r| r.is_some() && *r == asked[0] && r.is_some_and(|(rect, stop)| rect != note && !stop)),
        "{asked:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A phone's keyboard waits for the note to be touched: a dialog or a menu that takes the window
/// for a while (the palette, the settings, the status bar's view menu) doesn't bring it back when
/// it closes, over the note touched before.
#[test]
fn closing_an_overlay_does_not_bring_the_keyboard_back() {
    let (dir, mut s) = vault("keyboard-overlays");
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
    let note = h.state().editor.lines.first().map(|l| l.screen_rect().center()).expect("laid out");
    tap(&mut h, note);
    h.run();
    assert!(h.output().platform_output.ime.is_some(), "touched: asks for the keyboard");
    // The palette: the keyboard waits for the next touch once it closes.
    h.state_mut().run("workspace.commandPalette", json!({}));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(h.state().palette.is_none());
    assert!(h.output().platform_output.ime.is_none(), "the palette closed: no keyboard");
    // The settings, closed with Back.
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.key_press(Key::BrowserBack);
    h.run();
    h.run();
    assert!(h.state().settings.is_none());
    assert!(h.output().platform_output.ime.is_none(), "the settings closed: no keyboard");
    // The status bar's view menu: a view picked.
    h.state_mut().soft_keyboard_shown(false);
    h.get_by_label("Live Preview").click();
    h.run();
    h.get_by_label("Source").click();
    h.run();
    h.run();
    assert!(h.output().platform_output.ime.is_none(), "the view picked: no keyboard");
    // Touched again, it asks.
    tap(&mut h, note);
    h.run();
    assert!(h.output().platform_output.ime.is_some(), "touched again: asks");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Back from Home, the note touched before does not bring the phone's keyboard back on its own:
/// Android shows the keyboard when the window gets the focus again, and it stays down until the
/// note is touched (as Obsidian's).
#[test]
fn back_in_the_window_the_keyboard_waits_for_a_touch() {
    let (dir, mut s) = vault("keyboard-back");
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
    let note = h.state().editor.lines.first().map(|l| l.screen_rect().center()).expect("laid out");
    tap(&mut h, note);
    h.run();
    assert!(h.output().platform_output.ime.is_some(), "touched: asks for the keyboard");
    h.state_mut().soft_keyboard_shown(true);
    // Home: the window loses the focus, then gets it back.
    h.input_mut().focused = false;
    h.run();
    h.input_mut().focused = true;
    h.run();
    h.run();
    assert!(h.output().platform_output.ime.is_none(), "back in the window: no keyboard until a touch");
    tap(&mut h, note);
    h.run();
    assert!(h.output().platform_output.ime.is_some(), "touched again: asks for the keyboard");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A phone's keyboard, asked by the note: the call goes to the system once when the wish changes,
/// and a touch after the system's Back hid it asks again (the note's interrupt), which the call
/// takes over: winit's hide-and-show of the window's view would race the field's show.
#[test]
fn the_keyboard_is_asked_again_after_back_hid_it() {
    let ctx = egui::Context::default();
    // One frame: the note asks (with `again`, its interrupt) or not; the call and the interrupt
    // left in the request after it.
    let frame = |ctx: &egui::Context, asks: bool, again: bool, last: Option<bool>| {
        let mut out = None;
        let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
            if asks {
                ui.ctx().output_mut(|o| {
                    o.ime = Some(egui::output::IMEOutput {
                        purpose: egui::IMEPurpose::Normal,
                        rect: egui::Rect::ZERO,
                        cursor_rect: egui::Rect::ZERO,
                        should_interrupt_composition: again,
                    })
                });
            }
            let (wanted, call) = super::soft_keyboard_call(ui.ctx(), last);
            let left = ui.ctx().output(|o| o.ime.as_ref().map(|i| i.should_interrupt_composition));
            out = Some((wanted, call, left));
        });
        full.textures_delta.clear();
        out.expect("a frame ran")
    };
    // Touched: shown once.
    assert_eq!(frame(&ctx, true, false, None), (true, Some(true), Some(false)));
    // Asked on, frame after frame: nothing more to the system.
    assert_eq!(frame(&ctx, true, false, Some(true)), (true, None, Some(false)));
    // Back hid it (the app's wish is unchanged); touched again: asked again, the interrupt taken.
    assert_eq!(frame(&ctx, true, true, Some(true)), (true, Some(true), Some(false)));
    // Not asked any more (a dialog took the keys, say): hidden.
    assert_eq!(frame(&ctx, false, false, Some(true)), (false, Some(false), None));
}

/// Create new vault (#35, M35, as Obsidian's): on a computer, from the vault picker, in the
/// folder it names; the name typed, the window says which folder it makes; Enter makes the
/// vault and opens it. Escape goes back to the picker.
#[test]
fn a_new_vault_is_created_from_the_picker() {
    let (dir, s) = vault("new-vault");
    let mut h = harness(s);
    h.state_mut().browse(Some(dir.display().to_string()));
    h.run();
    h.get_by_label("Create new vault…").click();
    h.run();
    h.get_by_label("Create new vault");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.query_by_label("Create new vault").is_none() && h.query_by_label("Open a vault").is_some(), "back");
    h.get_by_label("Create new vault…").click();
    h.run();
    h.event(egui::Event::Text("Projets".into()));
    h.run();
    let made = dir.join("Projets");
    h.get_by_label(&format!("Pyrite creates the folder {}.", made.display()));
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().picker.is_none(), "done");
    assert_eq!(h.state().session.vault_root.as_deref(), Some(made.as_path()));
    assert!(made.join(".pyrite").is_dir());
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a phone, a new vault goes in the device's storage (recommended) or the app's own folder.
/// The device's needs the access to all files: without it, Create asks for it and makes
/// nothing; the app's folder needs none.
#[test]
fn a_phones_new_vault_goes_in_its_device_or_app_storage() {
    let (dir, s) = vault("new-vault-phone");
    let (device, own) = (dir.join("Documents"), dir.join("own"));
    std::fs::create_dir_all(&own).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s)
            .touch_screen()
            .own_folders(vec![own.clone(), dir.clone()])
            .vault_places(Some(device.clone()), Some(own.clone())),
    );
    h.state_mut().files_access_granted(false);
    h.state_mut().browse(None);
    h.run();
    h.get_by_label("Create new vault…").click();
    h.run();
    h.event(egui::Event::Text("Carnet".into()));
    h.run();
    h.get_by_label("Device storage");
    h.get_by_label("Create").click();
    h.run();
    assert!(h.state_mut().take_files_access_request(), "the access asked");
    assert!(!device.exists(), "nothing made");
    h.get_by_label("App storage").click();
    h.run();
    h.get_by_label("Create").click();
    h.run();
    let made = own.join("Carnet");
    assert_eq!(h.state().session.vault_root.as_deref(), Some(made.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A long touch or a right click on a link (#35, M12, as Obsidian's): its menu starts with the
/// link, then opens it (in this tab, a new one, beside), or creates its note when it has
/// none; Edit link selects its target to type over.
#[test]
fn a_links_menu_opens_creates_or_edits_it() {
    let (dir, mut s) = vault("link-menu");
    std::fs::write(dir.join("N.md"), "# N\n[[Missing]]\n[[A]]\n").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "N.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let secondary = |h: &mut Harness<'static, App>, block: usize| {
        let line = h.state().editor.lines.iter().find(|l| l.block == block).map(|l| l.screen_rect()).expect("laid out");
        let p = egui::pos2(line.left() + 3.0, line.center().y);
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
    };
    secondary(&mut h, 1);
    h.get_by_label("Missing");
    assert!(h.query_by_label("Open link").is_none());
    h.get_by_label("Edit link").click();
    h.run();
    let sel = h.state().session.tab.sel;
    assert_eq!((sel.anchor.block, sel.anchor.off, sel.focus.off), (1, 2, 9), "Missing selected");
    secondary(&mut h, 1);
    assert!(h.query_by_label("Add link").is_none(), "a link's word: no link to add");
    h.get_by_label("Create this file").click();
    h.run();
    assert!(dir.join("Missing.md").exists());
    assert_eq!(h.state().session.tab.path.as_deref(), Some(dir.join("Missing.md").as_path()));
    h.state_mut().run("file.open", json!({"path": "N.md"}));
    h.run();
    secondary(&mut h, 2);
    h.get_by_label("Open in new tab");
    h.get_by_label("Open to the right");
    h.get_by_label("Open link").click();
    h.run();
    assert!(h.state().session.tab.path.as_deref().is_some_and(|p| p.ends_with("A.md")));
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

/// A canvas by touch (#35, M19), as Obsidian's on a phone: its buttons in a column at the
/// right edge, clear of the navigation bar; a long touch opens its menu with what to add; a
/// card touched gets a bar (remove, zoom, write, ⋮).
#[test]
fn a_canvas_by_touch() {
    let (dir, mut s) = vault("canvas-touch");
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    h.run();
    let fit = h.get_by_label("Zoom to fit").rect();
    let undo = h.get_by_label("Undo (Mod+Z)").rect();
    assert!(
        fit.right() > 340.0 && (undo.center().x - fit.center().x).abs() < 1.0,
        "a column at the right: {fit:?} {undo:?}"
    );
    // The board's menu has what to add: a card, here.
    let press = |h: &mut Harness<'static, App>, pos, button| {
        h.hover_at(pos);
        h.run();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE });
            if !pressed {
                // A finger lifted: no pointer left over the board.
                h.event(egui::Event::PointerGone);
            }
            h.run();
        }
    };
    // (A long touch is a secondary click to egui.)
    press(&mut h, egui::pos2(150.0, 300.0), egui::PointerButton::Secondary);
    h.get_by_label("Add card").click();
    h.run();
    h.run();
    let board = h.state().session.tab.canvas.as_ref().unwrap();
    assert_eq!(board.canvas.nodes.len(), 1, "a card added");
    // Selected, the card gets its bar.
    h.key_press(egui::Key::Escape);
    h.run();
    let id = h.state().session.tab.canvas.as_ref().unwrap().canvas.nodes[0].id.clone();
    let at = h.state().board.screen_rect(&h.state().session, &id).unwrap().center();
    press(&mut h, at, egui::PointerButton::Primary);
    h.get_by_label("Zoom to Selection");
    h.get_by_label("Remove Cards").click();
    h.run();
    assert!(h.state().session.tab.canvas.as_ref().unwrap().canvas.nodes.is_empty(), "removed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A base on a phone (#35, M20), as Obsidian's: one row, the view's name ▾, ⚙ (sort, filter,
/// group, properties, results), 🔍 (the search field shows), +.
#[test]
fn a_base_on_a_phone() {
    let (dir, mut s) = vault("base-phone");
    s.run("bases.new", &json!({"name": "Books"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    h.run();
    assert!(h.query_by_label("Search").is_some(), "🔍");
    assert!(h.query_by_label("Sort").is_none(), "sorting is under ⚙");
    let row = h.get_by_label("Display").rect().center().y;
    assert!((h.get_by_label("New Item").rect().center().y - row).abs() < 1.0, "one row");
    let rows = h.get_by_label("Display").rect().bottom();
    assert!(rows < 200.0, "the bar is a row, the table right under it: {rows}");
    h.get_by_label("Display").click();
    h.run();
    for label in ["Sort", "Filter", "Group By"] {
        assert!(h.query_by_label_contains(label).is_some(), "{label} under ⚙");
    }
    h.key_press(egui::Key::Escape);
    h.run();
    h.get_by_label("Search").click();
    h.run();
    assert!(h.query_by_label_contains("Search").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a phone the settings fill the screen, one page at a time, as Obsidian's: the sections,
/// then the one touched under a line that goes back; Back goes to the list, then closes.
#[test]
fn a_phones_settings_show_one_page_at_a_time() {
    let mut h = narrow_harness(Session::new(pyrite_engine::model::Document::new()));
    h.run();
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    let search = h.get_by_role(egui::accesskit::Role::TextInput).rect();
    assert!(search.width() > 300.0, "the list takes the width: {search:?}");
    assert!(h.query_by_label("Readable line length").is_none(), "no section's settings yet");
    h.get_all_by_label("Files and links").next().unwrap().click();
    h.run();
    assert!(h.query_all_by_label("Files and links").next().is_some(), "its title");
    assert!(h.query_by_label("General").is_none(), "the list is gone");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.state().settings.is_some() && h.query_by_label("General").is_some(), "back to the list");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.state().settings.is_none(), "then closed");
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

/// A base's dialogs: the filter (a condition added, saved; then the base's own, from All
/// views; Escape leaves it), and a formula, saved with its column.
#[test]
fn a_bases_dialogs_save_what_they_ask() {
    let (dir, mut s) = vault("base-dialogs");
    s.run("bases.new", &json!({"name": "Books"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.run();
    let base = |h: &Harness<'static, App>| h.state().session.tab.base.as_ref().unwrap().clone();
    h.get_by_label("Filter").click();
    h.run();
    h.get_by_label("Add Condition").click();
    h.run();
    h.get_by_label("Save").click();
    h.run();
    let view = base(&h).current().unwrap().filters.clone();
    assert!(view.is_some(), "the view's filter: {view:?}");
    h.get_by_label("Filter").click();
    h.run();
    h.get_by_label("All views").click();
    h.run();
    h.get_by_label("Add Condition").click();
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert!(base(&h).base.filters.is_some(), "the base's filter");
    // Escape closes without saving.
    h.get_by_label("Filter").click();
    h.run();
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Add Condition").is_none());
    // A formula: named, written, saved with its column.
    h.get_by_label("Properties").click();
    h.run();
    h.get_by_label("Add Formula").click();
    h.run();
    let fields = h.get_all_by_role(egui::accesskit::Role::TextInput).count();
    assert!(fields >= 1, "its name");
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().click();
    h.run();
    h.event(egui::Event::Text("twice".into()));
    h.run();
    h.get_by_role(egui::accesskit::Role::MultilineTextInput).click();
    h.run();
    h.event(egui::Event::Text("1 + 1".into()));
    h.run();
    h.get_by_label("Save").click();
    h.run();
    let b = base(&h);
    assert!(b.base.formulas.iter().any(|(n, f)| n == "twice" && f == "1 + 1"), "{:?}", b.base.formulas);
    assert!(b.current().unwrap().order.iter().any(|c| c == "formula.twice"), "its column");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The editor's menu, its submenus: Insert lists what goes in; Paragraph › Heading 2 makes
/// the line a heading.
#[test]
fn the_editors_menu_formats_from_its_submenus() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("Words").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let line = h.state().editor.lines.iter().find(|l| l.block == 0).map(|l| l.screen_rect()).expect("line");
    let p = egui::pos2(line.left() + 12.0, line.center().y);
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
    h.run();
    h.get_by_label("Insert").hover();
    h.run();
    assert!(h.query_by_label("Code block").is_some() && h.query_by_label("Diagram").is_some());
    h.get_by_label("Paragraph").hover();
    h.run();
    h.get_all_by_label("Heading 2").last().expect("the menu row").click();
    h.run();
    h.run();
    assert_eq!(h.state().session.tab.doc.block(0).unwrap().text, "## Words");
}

/// The context menu opened from the keyboard reaches its submenus as the right click's does
/// (in a plain area, going to a submenu's row closed it): Paragraph › Heading 2.
#[test]
fn the_keyboards_context_menu_reaches_its_submenus() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("Words").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("editor.contextMenu", json!({}));
    h.run();
    h.run();
    h.get_by_label("Paragraph").hover();
    h.run();
    h.get_all_by_label("Heading 2").last().expect("the submenu's row").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.block(0).unwrap().text, "## Words");
    assert!(!h.state().editor.caret_menu.is_open(), "closed once chosen");
}

/// The window in French asks `tr` for no text the catalog lacks: the settings (every section),
/// the commands, the editor's menu and its submenus, every panel, the help, the graph, a base
/// and its menus. The gate sees only
/// the texts written as `tr("…")`; this sees those given as lists and descriptions.
#[test]
fn the_window_in_french_lacks_no_translation() {
    use pyrite_i18n::{Lang, tr};
    pyrite_i18n::set_language(Lang::Fr);
    pyrite_i18n::record_misses();
    let (dir, mut s) = vault("french");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("select.all", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    // The settings, each section.
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    let sections =
        pyrite_engine::cmd::settings::describe(&h.state().session)["sections"].as_array().map_or(0, Vec::len);
    for i in 0..sections {
        h.state_mut().settings.as_mut().unwrap().section = i;
        h.run();
    }
    h.state_mut().settings = None;
    h.run();
    // The commands, nothing typed, then a word.
    h.state_mut().run("workspace.commandPalette", json!({}));
    h.run();
    h.event(egui::Event::Text("lien".into()));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    // The editor's menu and its submenus.
    h.state_mut().run("editor.contextMenu", json!({}));
    h.run();
    h.run();
    for sub in ["Format", "Paragraph", "Insert"] {
        h.get_by_label(tr(sub)).hover();
        h.run();
    }
    h.key_press(Key::Escape);
    h.run();
    // The panels, each.
    for show in [
        "workspace.showBacklinks",
        "workspace.showOutgoing",
        "workspace.showOutline",
        "workspace.showProperties",
        "workspace.showFootnotes",
        "workspace.showLocalGraph",
        "workspace.showTags",
        "workspace.showBookmarks",
        "workspace.showFiles",
    ] {
        h.state_mut().run(show, json!({}));
        // (The local graph moves while it settles.)
        h.step();
    }
    h.state_mut().run("workspace.showSearch", json!({"query": "alpha"}));
    h.step();
    h.step();
    // The help, the graph.
    h.state_mut().run("workspace.openHelp", json!({}));
    h.step();
    h.key_press(Key::Escape);
    h.step();
    h.state_mut().run("graph.open", json!({}));
    h.step();
    h.step();
    // A base and its menus.
    h.state_mut().run("bases.new", json!({"name": "Livres"}));
    h.step();
    h.step();
    for menu in ["Sort", "Properties", "Group By"] {
        h.get_by_label(tr(menu)).click();
        h.step();
        h.key_press(Key::Escape);
        h.step();
    }
    h.get_by_label(tr("Filter")).click();
    h.step();
    h.key_press(Key::Escape);
    h.step();
    pyrite_i18n::set_language(Lang::En);
    // A key's name and a placeholder that is a default value (a folder, a date's format) are
    // looked up in their context and stay as they are where the language has nothing else.
    let by_design = |k: &&String| k.starts_with("key\u{4}") || k.starts_with("placeholder\u{4}");
    let missed: Vec<String> = pyrite_i18n::misses().iter().filter(|k| !by_design(k)).cloned().collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(missed.is_empty(), "{} texts without a French translation: {missed:#?}", missed.len());
}

/// Down from a row's start goes down a row each time, the caret shown at the start of the row
/// it reaches (owner's bug, 2026-11-13 « line ends »: in a long paragraph the caret went
/// to the end of the row above, the same place in the text, and Down then stayed there).
#[test]
fn down_from_a_rows_start_goes_down_every_row() {
    let para = "Une phrase assez longue pour que le paragraphe passe à la ligne plusieurs fois. ".repeat(12);
    let mut s = Session::new(pyrite_engine::model::Document::from_text(&format!("{para}\n\nfin")).unwrap());
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    let shown = |h: &Harness<'static, App>| {
        let st = h.state();
        st.editor.caret_on_screen(&st.session.tab.doc, st.session.tab.sel.focus).expect("the caret")
    };
    let rows = h.state().editor.line_frame(0).map(|r| r.height()).expect("the paragraph") / shown(&h).height();
    assert!(rows > 9.0, "the paragraph wraps: {rows} rows");
    let mut last = shown(&h);
    // Rows in view, the view not scrolled.
    for k in 1..=8 {
        h.key_press(Key::ArrowDown);
        h.run();
        let now = shown(&h);
        assert!(now.top() > last.top() + 1.0, "Down {k}: the caret stays at {now:?}, from {last:?}");
        assert!((now.left() - last.left()).abs() < 1.0, "Down {k}: at the row's start, {now:?} under {last:?}");
        last = now;
    }
}

/// End from before a bold run that opens a long paragraph goes to the end of the row as it
/// shows once the caret has left the run (owner's bug, 2026-12-14: Live Preview showed the
/// `**` around the caret, End found the row's end with them, and the row, laid out again
/// without them, went on past the caret).
#[test]
fn end_goes_to_the_end_of_the_row_as_shown() {
    let para = format!("**État :** {}", "une phrase assez longue pour passer à la ligne plusieurs fois. ".repeat(8));
    let mut s = Session::new(pyrite_engine::model::Document::from_text(&format!("{para}\n\nfin")).unwrap());
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press(Key::End);
    h.run();
    let st = h.state();
    let (doc, focus) = (&st.session.tab.doc, st.session.tab.sel.focus);
    let row = st.editor.caret_row(doc, focus).expect("the caret's row");
    let text = doc.block(0).map(|b| b.text.clone()).unwrap_or_default();
    // The caret ends the first row as shown, before the space it breaks after.
    let first = st.editor.caret_row(doc, pyrite_engine::model::Pos::new(0, 0)).expect("the first row");
    assert_eq!(focus.off + 1, first.end, "End at {:?}, the first row {first:?} ({row:?})", text.get(..focus.off));
    assert!(focus.off > 20, "{}", focus.off);
}

/// Split Note by Headings asks first (owner's request, 2026-12-14): the notes it will make
/// are named; Cancel leaves everything, Split splits.
#[test]
fn a_split_is_confirmed_first() {
    let (dir, mut s) = vault("confirm-split");
    std::fs::write(dir.join("Cours.md"), "Intro\n\n## Bach\nCantates\n\n## Mozart\nRequiem").unwrap();
    s.run("file.open", &json!({"path": "Cours.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.splitByHeadings", json!({}));
    h.run();
    h.get_by_label("Split “Cours” into these notes, in its folder?");
    h.get_by_label("• Bach");
    h.get_by_label("• Mozart");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(!dir.join("Bach.md").exists() && h.query_by_label("• Bach").is_none());
    h.state_mut().run("file.splitByHeadings", json!({}));
    h.run();
    h.get_by_label("Split").click();
    h.run();
    assert_eq!(std::fs::read_to_string(dir.join("Bach.md")).unwrap(), "Cantates");
    assert_eq!(std::fs::read_to_string(dir.join("Mozart.md")).unwrap(), "Requiem");
    assert_eq!(h.state().session.tab.doc.plain_text(), "Intro\n\n[[Bach]]\n\n[[Mozart]]");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The name of a file moved, as the confirmation shows it: after the last `/`, or the last `\`
/// of a Windows path (the question named the whole path there).
#[test]
fn a_moved_files_name_is_its_last_part_on_every_system() {
    use crate::palette::moved;
    assert_eq!(moved(&json!({"from": "/vault/A.md"})), Some(Some("A.md".to_string())));
    assert_eq!(moved(&json!({"from": r"C:\Users\me\Vault\A.md"})), Some(Some("A.md".to_string())));
    assert_eq!(moved(&json!({"paths": [r"D:\Notes\B.md"]})), Some(Some("B.md".to_string())));
    assert_eq!(moved(&json!({"paths": ["a.md", "b.md"]})), Some(None));
}

/// The middle button on a link opens its note in a new tab, the tab clicked in keeping its own;
/// Alt+Left and Alt+Right walk back and forth through the notes a tab showed, as in a web
/// browser (the owner's requests, 2026-12-21).
#[test]
fn the_middle_button_opens_a_new_tab_and_alt_arrows_walk_the_tab() {
    let dir = temp_root().join(format!("pyrite-ui-middle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "go to [[B]] now").unwrap();
    std::fs::write(dir.join("B.md"), "# B").unwrap();
    std::fs::write(dir.join("C.md"), "# C").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let name = |h: &Harness<'static, App>| {
        h.state().session.tab.path.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned())
    };
    let doc = h.state().session.tab.doc.clone();
    let p = h.state().editor.point_of(&doc, pyrite_engine::model::Pos::new(0, 8)).expect("the link is shown");
    h.hover_at(p);
    h.run();
    for pressed in [true, false] {
        let (button, modifiers) = (egui::PointerButton::Middle, Modifiers::NONE);
        h.event(egui::Event::PointerButton { pos: p, button, pressed, modifiers });
    }
    h.run();
    let tabs: Vec<String> = h.state().session.tabs().iter().map(|t| t.title.clone()).collect();
    assert_eq!(tabs.len(), 2, "{tabs:?}");
    assert_eq!(name(&h).as_deref(), Some("B"), "the new tab shows the link's note");
    h.state_mut().run("workspace.prevTab", json!({}));
    h.run();
    assert_eq!(name(&h).as_deref(), Some("A"), "the tab clicked in keeps its note");

    h.state_mut().run("file.open", json!({"path": "C.md"}));
    h.run();
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
    h.run();
    assert_eq!(name(&h).as_deref(), Some("A"), "Alt+Left: back");
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowRight);
    h.run();
    assert_eq!(name(&h).as_deref(), Some("C"), "Alt+Right: forward");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Click for real at `at` of the open note, `held` held: the press and the release in frames
/// of their own, once the pointer rests there.
fn click_holding(h: &mut Harness<'static, App>, at: egui::Pos2, held: Modifiers) {
    h.event(egui::Event::ModifiersChanged(held));
    for pressed in [None, Some(true), Some(false)] {
        h.event(egui::Event::PointerMoved(at));
        if let Some(pressed) = pressed {
            let button = egui::PointerButton::Primary;
            h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: held });
        }
        // Not until idle: with Mod held, the link's preview is on its way; and a button held
        // more than 0.8 s is a drag.
        h.run_steps(2);
    }
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
}

/// What a click `dx` points from offset `at` of A.md's line `line` leads to, the caret at
/// `caret` of the same line: the note shown, how many tabs, the caret.
fn after_a_click(mode: &str, text: &str, caret: usize, at: usize, dx: f32, held: Modifiers) -> (String, usize, usize) {
    // The tests that click run side by side: a vault each time.
    static CLICKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = CLICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = temp_root().join(format!("pyrite-ui-linkclick-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), text).unwrap();
    std::fs::write(dir.join("B.md"), "# B").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": mode})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": caret}})).unwrap();
    let mut h = harness(s);
    h.run();
    let doc = h.state().session.tab.doc.clone();
    let p = h.state().editor.point_of(&doc, pyrite_engine::model::Pos::new(0, at)).expect("the line is shown");
    click_holding(&mut h, p + egui::vec2(dx, 0.0), held);
    let s = &h.state().session;
    let note = s.tab.path.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned());
    let found = (note.unwrap_or_default(), s.tabs().len(), s.tab.sel.focus.off);
    let _ = std::fs::remove_dir_all(&dir);
    found
}

/// Owner's bug (2026-12-21): a click on a link follows it on the caret's line too, where it
/// only placed the caret; it is edited by going into it from beside, and a click then places
/// the caret.
#[test]
fn a_click_follows_a_link_on_the_carets_line() {
    let click = |text, caret, at, dx| after_a_click("livePreview", text, caret, at, dx, Modifiers::NONE);
    let followed = ("B".to_string(), 1, 0);
    assert_eq!(click("go to [[B]] now", 0, 9, -2.0), followed);
    assert_eq!(click("go to [bee](B.md) now", 0, 9, 0.0), followed);
    assert_eq!(click("[[B]] now", 0, 3, -2.0), followed, "beside it, its source shows: still a link");
    assert_eq!(click("go to [[B]]", 0, 11, 30.0), ("A".to_string(), 1, 11), "past the text: the caret, beside it");
    assert_eq!(click("go to [[B]] now", 0, 11, 1.0), ("A".to_string(), 1, 11), "on the space after it: past the `]]`");
    assert_eq!(click("go to **B** now", 0, 11, 1.0), ("A".to_string(), 1, 11), "bold text too");
    assert_eq!(click("go to [[B]] now", 9, 9, 0.0), ("A".to_string(), 1, 9), "the caret in it: it is edited");
    let source = after_a_click("source", "go to [[B]] now", 0, 9, 0.0, Modifiers::NONE);
    assert_eq!(source, ("A".to_string(), 1, 9), "Source mode: text");
}

/// Mod+click on a link opens it in a new tab in every view, wherever the caret is; Shift+click
/// over one selects to there.
#[test]
fn mod_click_on_a_link_opens_a_new_tab_everywhere() {
    for (mode, caret) in [("livePreview", 0), ("livePreview", 9), ("source", 0), ("reading", 0)] {
        let (note, tabs, _) = after_a_click(mode, "go to [[B]] now", caret, 9, -2.0, Modifiers::COMMAND);
        assert_eq!((note.as_str(), tabs), ("B", 2), "{mode}, the caret at {caret}");
    }
    let (note, tabs, _) = after_a_click("livePreview", "go to [[B]] now", 0, 9, -2.0, Modifiers::SHIFT);
    assert_eq!((note.as_str(), tabs), ("A", 1), "Shift+click is for the text");
}

/// The preview Mod shows over a link in the middle of a low window stands beside the link,
/// never over it, where it took the click.
#[test]
fn a_preview_in_a_low_window_leaves_the_link_to_the_click() {
    let text = "go to [[B]] now";
    let lines = format!("x\n\n{text}");
    let dir = temp_root().join(format!("pyrite-ui-lowpreview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), lines).unwrap();
    std::fs::write(dir.join("B.md"), "long\n\n".repeat(60)).unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let doc = h.state().session.tab.doc.clone();
    let p = h.state().editor.point_of(&doc, pyrite_engine::model::Pos::new(2, 9)).expect("the line is shown")
        - egui::vec2(2.0, 0.0);
    h.input_mut().events.push(egui::Event::ModifiersChanged(Modifiers::COMMAND));
    h.input_mut().events.push(egui::Event::PointerMoved(p));
    h.run_steps(8);
    let (_, shown) = h.state().preview.shown().expect("Mod held: the preview shows");
    assert!(!shown.contains(p), "{shown:?} covers the link at {p:?}");
    click_holding(&mut h, p, Modifiers::COMMAND);
    assert_eq!(h.state().session.tabs().len(), 2, "the click reached the link");
    let _ = std::fs::remove_dir_all(&dir);
}
