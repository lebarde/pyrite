//! A canvas: its cards moved, connected, written in, by mouse and by touch.

use super::*;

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
