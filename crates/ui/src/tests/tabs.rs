//! Tabs and panes: opened, switched, dragged, pinned, split, and gone back through.

use super::*;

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
    use crate::tabs::{DropAt, Drops};
    use egui::{Rect, pos2};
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
