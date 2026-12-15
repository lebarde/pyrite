//! The file explorer follows the note shown (owner's requests).

use crate::App;
use crate::tests::harness;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pyrite_engine::Session;
use serde_json::json;

/// A vault of 80 notes in folders `F0`…`F7`, and `Z/deep/End.md` last.
fn big_vault(name: &str) -> (std::path::PathBuf, Session) {
    let dir = crate::tests::temp_root().join(format!("pyrite-ui-x-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for f in 0..8 {
        std::fs::create_dir_all(dir.join(format!("F{f}"))).unwrap();
        for i in 0..10 {
            std::fs::write(dir.join(format!("F{f}/N{f}{i}.md")), "x\n").unwrap();
        }
    }
    std::fs::create_dir_all(dir.join("Z/deep")).unwrap();
    std::fs::write(dir.join("Z/deep/End.md"), "x\n").unwrap();
    std::fs::write(dir.join("A.md"), "x\n").unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

/// The explorer's row named `name`, if drawn in view.
fn row(h: &Harness<'_, App>, name: &str) -> Option<egui::Rect> {
    h.query_all_by_label(name).map(|n| n.rect()).find(|r| r.left() < 260.0 && r.top() > 60.0 && r.bottom() < 570.0)
}

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.run();
    }
}

/// The note shown in another tab, a note opened or made: its row is in view.
#[test]
fn the_explorer_follows_tabs_and_new_notes() {
    let (dir, s) = big_vault("tabs");
    let mut h = harness(s);
    settle(&mut h);
    h.state_mut().run("file.open", json!({"path": "Z/deep/End.md"}));
    settle(&mut h);
    assert!(row(&h, "End").is_some(), "a note opened");
    h.state_mut().run("workspace.newTab", json!({}));
    settle(&mut h);
    h.state_mut().run("file.open", json!({"path": "F0/N00.md"}));
    settle(&mut h);
    assert!(row(&h, "N00").is_some(), "a note opened in a new tab");
    assert!(row(&h, "End").is_none());
    h.state_mut().run("workspace.prevTab", json!({}));
    settle(&mut h);
    assert!(row(&h, "End").is_some(), "back to the tab before");
    // Scrolled away by hand, then to the other tab.
    wheel(&mut h, 4000.0);
    assert!(row(&h, "N00").is_none());
    h.state_mut().run("workspace.nextTab", json!({}));
    settle(&mut h);
    assert!(row(&h, "N00").is_some(), "the tab after");
    // A note made, then named from its title.
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    settle(&mut h);
    assert!(row(&h, "Untitled").is_some(), "a note made");
    h.input_mut().events.push(egui::Event::Text("Zzz".into()));
    h.run();
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(row(&h, "Zzz").is_some(), "the note named");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-12-02): the file explorer shown again (from another view of the
/// sidebar, or the sidebar shown again) is on the open note, though the list was scrolled away.
#[test]
fn the_explorer_shown_again_is_on_the_open_note() {
    let (dir, s) = big_vault("again");
    let mut h = harness(s);
    settle(&mut h);
    h.state_mut().run("file.open", json!({"path": "F0/N00.md"}));
    settle(&mut h);
    wheel(&mut h, 4000.0);
    assert!(row(&h, "N00").is_none(), "scrolled away");
    h.state_mut().run("workspace.showSearch", json!({}));
    settle(&mut h);
    h.state_mut().run("workspace.showFiles", json!({}));
    settle(&mut h);
    assert!(row(&h, "N00").is_some(), "the view chosen again");
    // Scrolled by hand while shown: the list stays where it is put.
    wheel(&mut h, 4000.0);
    settle(&mut h);
    assert!(row(&h, "N00").is_none(), "left where it was scrolled");
    h.state_mut().run("workspace.toggleLeftSidebar", json!({}));
    settle(&mut h);
    h.state_mut().run("workspace.toggleLeftSidebar", json!({}));
    settle(&mut h);
    assert!(row(&h, "N00").is_some(), "the sidebar shown again");
    let _ = std::fs::remove_dir_all(&dir);
}

fn wheel(h: &mut Harness<'_, App>, dy: f32) {
    h.hover_at(egui::pos2(150.0, 300.0));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -dy),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(60);
}
