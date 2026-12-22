//! A link in a note: followed by a click, previewed under the pointer, its menu.

use super::*;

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
