//! The soft keyboard: when it is asked for, and what it is told of the text.

use super::*;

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
