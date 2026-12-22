//! Vim's keys in the window.

use super::*;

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
