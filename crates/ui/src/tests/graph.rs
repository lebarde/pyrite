//! The graph view: its dots, its settings, its time lapse, and the local graph of a side panel.

use super::*;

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

/// Our own notes, of known subjects (`crates/atlas/src/tests`), in a vault.
pub(super) fn told_vault(name: &str) -> (std::path::PathBuf, Session) {
    let dir = fresh_dir(name);
    for note in include_str!("../../../atlas/src/tests/notes_en.txt").split("=== ").skip(1) {
        let (head, body) = note.split_once('\n').unwrap();
        std::fs::write(dir.join(format!("{}.md", head.split_once(" | ").unwrap().1)), body).unwrap();
    }
    std::fs::write(dir.join("Links.md"), "[[Slugs]] [[Pizza night]] [[Nobody wrote it]]").unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

/// Frames until `ready`, the map being drawn on its own thread.
pub(super) fn wait_for(h: &mut Harness<'static, App>, ready: impl Fn(&App) -> bool) {
    for _ in 0..500 {
        h.run_steps(1);
        if ready(h.state()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("not ready after five seconds");
}

fn place_of(h: &Harness<'static, App>, id: &str) -> egui::Pos2 {
    h.state().graph.screen_pos(id).unwrap_or_else(|| panic!("{id} isn't drawn"))
}

/// The graph laid out by subject: the dots glide to the map and rest there, a dot isn't one's to move, a
/// question is answered, `M` goes back to the links, and the window sleeps when nothing moves.
#[test]
fn the_graph_goes_on_the_map_and_back() {
    let (dir, s) = told_vault("onmap");
    let mut h = harness(s);
    h.run();
    h.state_mut().run("graph.openMap", json!({}));
    wait_for(&mut h, |a| a.graph.on_map());
    h.run_steps(400);
    assert!(!h.state().graph.moving());
    let near = |h: &Harness<'static, App>, a: &str, b: &str| place_of(h, a).distance(place_of(h, b));
    assert!(near(&h, "Sunday loaf.md", "Pizza night.md") < near(&h, "Sunday loaf.md", "Slugs.md"));
    // What isn't a note is by those that name it.
    assert!(near(&h, "Nobody wrote it", "Links.md") < 60.0);
    // A drag from a dot moves the whole map, the dot with it.
    let (a, b) = (place_of(&h, "Slugs.md"), place_of(&h, "Pizza night.md"));
    drag(&mut h, a, a + egui::vec2(40.0, 30.0));
    let moved = place_of(&h, "Slugs.md") - a;
    assert!(moved.length() > 10.0 && (place_of(&h, "Pizza night.md") - b - moved).length() < 0.5, "{moved:?}");
    // A question typed in its field.
    h.state_mut().run("map.search", json!({}));
    h.run_steps(3);
    h.event(egui::Event::Text("planets in the telescope".into()));
    wait_for(&mut h, |a| a.session.vault_map.question.is_some());
    let near: Vec<String> =
        h.state().session.vault_map.question.as_ref().unwrap().near.iter().map(|n| n.0.clone()).collect();
    assert!(near.contains(&"First night with the telescope.md".to_string()), "{near:?}");
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    // Nothing moves: no frame is asked for any more (`try_run` says when frames never end).
    assert!(h.try_run().is_ok(), "the window sleeps");
    // Back to the links, by its key.
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.run_steps(2);
    h.key_press(Key::M);
    h.run_steps(3);
    assert!(!h.state().graph.on_map() && h.state().graph.moving());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The related notes, in the right panel: why each is there, and a link to it written at a click.
#[test]
fn related_notes_are_linked_at_a_click() {
    let (dir, mut s) = told_vault("related");
    s.run("file.open", &json!({"path": "Sunday loaf.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("workspace.showRelated", json!({}));
    wait_for(&mut h, |a| pyrite_engine::vault_map::shown(&a.session).is_some());
    h.run_steps(5);
    h.get_by_label("Not linked yet");
    let first = h.get_all_by_label("Link").next().unwrap();
    first.click();
    h.run_steps(5);
    let text = h.state().session.tab.doc.plain_text();
    assert!(text.starts_with("[["), "{text}");
    let linked = text.split_once("[[").unwrap().1.split_once("]]").unwrap().0.to_string();
    let bread = [
        "Sourdough starter",
        "Oven temperature",
        "Rye and spelt",
        "Baker's percentages",
        "Why the crumb was dense",
        "Pizza night",
    ];
    assert!(bread.contains(&linked.as_str()), "{linked}");
    h.state_mut().run("file.save", json!({}));
    wait_for(&mut h, |a| {
        a.session.graph.backlinks(&pyrite_engine::model::VaultPath::new(&format!("{linked}.md")).unwrap()).len() == 1
    });
    h.run_steps(10);
    h.get_by_label("Linked");
    let _ = std::fs::remove_dir_all(&dir);
}
