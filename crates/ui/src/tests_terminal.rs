//! Terminals in tabs: opened from an empty tab, painted, typed in, selected and copied from,
//! asked about before they close. (Not on the web, which has none.)
#![cfg(not(target_arch = "wasm32"))]

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pyrite_engine::Session;
use serde_json::json;

use crate::App;

/// A window of 900 by 600 points whose frames are 1/60 s apart (a double click's two clicks
/// are close in time).
fn harness(s: Session) -> Harness<'static, App> {
    Harness::builder().with_size(egui::vec2(900.0, 600.0)).with_step_dt(1.0 / 60.0).with_max_steps(240).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s),
    )
}

/// Press and release the main button at `pos`, `times` in a row, a frame apart.
fn clicks(h: &mut Harness<'static, App>, pos: egui::Pos2, times: usize) {
    h.hover_at(pos);
    h.step();
    for _ in 0..times {
        for pressed in [true, false] {
            let (button, modifiers) = (egui::PointerButton::Primary, Modifiers::NONE);
            h.event(egui::Event::PointerButton { pos, button, pressed, modifiers });
            h.step();
        }
    }
}

/// Ctrl, as Linux and Windows hold it (it is Pyrite's Mod there).
const CTRL: Modifiers = Modifiers { ctrl: true, command: true, alt: false, shift: false, mac_cmd: false };
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..CTRL };

/// A vault of one note.
fn vault(name: &str) -> (std::path::PathBuf, Session) {
    let dir = std::env::temp_dir().join(format!("pyrite-ui-terminal-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "# A\nalpha\n").unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

/// A window whose active tab is a terminal without a program: the test writes its screen.
fn offline(name: &str) -> (std::path::PathBuf, Harness<'static, App>) {
    let (dir, s) = vault(name);
    let mut h = harness(s);
    h.run();
    h.state_mut().run("terminal.open", json!({}));
    let tab = h.state().session.tab.terminal.clone().expect("a terminal tab");
    let size = pyrite_terminal::Size::default();
    assert!(tab.attach(pyrite_terminal::Terminal::offline(&pyrite_terminal::Options::default(), size)));
    h.run();
    (dir, h)
}

fn terminal<'h>(h: &'h Harness<'static, App>) -> &'h pyrite_terminal::Terminal {
    h.state().session.tab.terminal.as_ref().and_then(|t| t.terminal()).expect("a started terminal")
}

/// Whether tab `id`'s terminal was told by the last frame that its tab is drawn.
fn shown(h: &Harness<'static, App>, id: u64) -> bool {
    h.state().session.terminal_of(id).and_then(|t| t.terminal()).expect("tab id's terminal").shown()
}

/// Where the cell at `line`, `col` is on the screen (its middle).
fn cell(h: &Harness<'static, App>, line: usize, col: usize) -> egui::Pos2 {
    let (inner, cell) = h.state().terminals.drawn(h.state().session.tab.id).expect("drawn");
    inner.min + egui::vec2((col as f32 + 0.5) * cell.x, (line as f32 + 0.5) * cell.y)
}

fn copied(h: &Harness<'static, App>) -> Vec<String> {
    h.output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

/// A terminal tab the window doesn't draw asks for no frame: its terminal is told hidden, and
/// shown again the moment its tab is painted (its missed frames come back as one).
#[test]
fn a_terminal_tab_shows_its_frames_only_while_it_is_drawn() {
    let (dir, mut h) = offline("hidden");
    let id = h.state().session.tab.id;
    let index = h.state().session.tab_index(id).expect("its index");
    assert!(shown(&h, id), "its tab is drawn");
    // The note takes the pane: the terminal's tab is in the background.
    h.state_mut().run("file.open", json!({"path": "A.md", "newTab": true}));
    h.run();
    assert!(!shown(&h, id), "its tab is not drawn");
    h.state_mut().run("workspace.goToTab", json!({"index": index}));
    h.run();
    assert!(shown(&h, id), "its tab is drawn again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The terminal fills its pane: as many cells as fit, and what the program wrote shows.
#[test]
fn a_terminal_tab_paints_its_screen_and_fits_its_pane() {
    let (dir, mut h) = offline("paints");
    terminal(&h).feed(b"hello \x1b[31mred\x1b[0m world\r\n");
    h.run();
    let size = terminal(&h).size();
    assert!(size.cols > 40 && size.lines > 10, "{size:?}");
    assert!(terminal(&h).screen().text()[0].starts_with("hello red world"));
    // The tab is named after its program, and it is no empty tab.
    assert!(h.state().session.tabs().iter().any(|t| t.terminal && t.active));
    assert!(!h.state().session.tab_is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A double click selects a word, Shift+click extends it; the clipboard's keys copy it (Ctrl+Shift+C
/// here), and Copy on select copies at once.
#[test]
fn the_mouse_selects_and_copy_takes_the_selection() {
    let (dir, mut h) = offline("select");
    terminal(&h).feed(b"alpha beta gamma\r\n");
    h.run();
    let at = cell(&h, 0, 7);
    clicks(&mut h, at, 2);
    assert_eq!(terminal(&h).selected_text().as_deref(), Some("beta"));
    let mods = if cfg!(target_os = "macos") { Modifiers::MAC_CMD } else { CTRL_SHIFT };
    h.event(egui::Event::ModifiersChanged(mods));
    h.event(egui::Event::Copy);
    h.step();
    assert_eq!(copied(&h), ["beta"]);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    // Copy on select: the selection goes to the clipboard as the button is released.
    h.state_mut().run("terminal.setCopyOnSelect", json!({"value": true}));
    // (Later than a double click: a click alone.)
    h.run();
    let at = cell(&h, 0, 13);
    clicks(&mut h, at, 2);
    assert!(copied(&h).iter().any(|t| t == "gamma"), "{:?}", copied(&h));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The terminal's program gets the app's keys (Ctrl+W, Escape): only the window's own that
/// leave notes alone stay Pyrite's (the palette, the tabs).
#[test]
#[cfg(not(target_os = "macos"))]
fn the_terminal_keeps_its_keys_but_the_palette_still_opens() {
    let (dir, mut h) = offline("keys");
    let tabs = h.state().session.tab_count();
    h.key_press_modifiers(CTRL, Key::W);
    h.key_press(Key::Escape);
    h.event(egui::Event::Text("typed".into()));
    h.run();
    assert_eq!(h.state().session.tab_count(), tabs, "Ctrl+W is the program's");
    assert!(h.state().session.tab.terminal.is_some());
    assert!(h.state().palette.is_none());
    h.key_press_modifiers(CTRL_SHIFT, Key::P);
    h.run();
    assert!(h.state().palette.is_some(), "Ctrl+Shift+P opens the palette");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().palette.is_none());
    // Ctrl+Shift with Pyrite's Ctrl shortcuts: Ctrl+Shift+W closes the tab.
    h.key_press_modifiers(CTRL_SHIFT, Key::W);
    h.run();
    assert!(h.state().session.tab.terminal.is_none(), "Ctrl+Shift+W closed it (no program ran)");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The settings show the terminal's section, its colours named; a colour chosen there paints.
#[test]
fn the_terminal_settings_are_drawn() {
    let (dir, mut h) = offline("settings");
    h.state_mut().run("terminal.setColor", json!({}));
    h.run();
    assert!(h.query_by_label("Bright magenta").is_some());
    assert!(h.query_by_label("Scrollback").is_some() || h.query_by_label_contains("Scrollback").is_some());
    h.state_mut().run("terminal.setColor", json!({"slot": "background", "color": "#102030"}));
    h.run();
    let palette = h.state().terminals.palette.as_ref().map(|(_, p)| p.background);
    assert_eq!(palette, Some([0x10, 0x20, 0x30]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// With a real shell (Unix): it starts as its tab is drawn, typed text reaches it, Ctrl+C stops
/// its program; closing its tab asks first while it runs.
#[cfg(unix)]
mod shell {
    use super::*;

    /// Frames until `done`, or ten seconds.
    fn wait(h: &mut Harness<'static, App>, what: &str, done: impl Fn(&Harness<'static, App>) -> bool) {
        let start = std::time::Instant::now();
        while !done(h) {
            assert!(start.elapsed() < std::time::Duration::from_secs(10), "waited for {what}");
            std::thread::sleep(std::time::Duration::from_millis(20));
            h.step();
        }
    }

    fn type_line(h: &mut Harness<'static, App>, line: &str) {
        h.event(egui::Event::Text(line.into()));
        h.key_press(Key::Enter);
        h.step();
    }

    /// A window with a new tab, its terminal running `/bin/sh`.
    fn shell(name: &str) -> (std::path::PathBuf, Harness<'static, App>) {
        let (dir, s) = vault(name);
        let mut h = harness(s);
        h.run();
        h.state_mut().run("terminal.setShell", json!({"program": "/bin/sh"}));
        h.state_mut().run("workspace.newTab", json!({}));
        h.run();
        h.get_by_label("Open terminal").click();
        h.step();
        h.step();
        wait(&mut h, "the shell", |h| h.state().session.tab.terminal.as_ref().is_some_and(|t| t.running()));
        (dir, h)
    }

    #[test]
    fn an_empty_tab_becomes_a_shell_that_runs_what_is_typed() {
        let (dir, mut h) = shell("typed");
        assert_eq!(h.state().session.tab_count(), 2, "the empty tab became the terminal");
        type_line(&mut h, "echo pyrite$((40+2))");
        wait(&mut h, "the echo", |h| terminal(h).screen().text().iter().any(|l| l.contains("pyrite42")));
        // Ctrl+C (a Copy event without Shift) interrupts the program running.
        type_line(&mut h, "sleep 30");
        wait(&mut h, "sleep", |h| terminal(h).runs_a_program());
        h.event(egui::Event::ModifiersChanged(CTRL));
        h.event(egui::Event::Copy);
        h.step();
        h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
        wait(&mut h, "the interrupt", |h| !terminal(h).runs_a_program());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_a_running_terminal_asks_first() {
        let (dir, mut h) = shell("close");
        h.state_mut().run("workspace.closeTab", json!({}));
        h.run();
        assert!(h.query_by_label("A program is running in this terminal: closing the tab ends it.").is_some());
        h.get_by_label("Cancel").click();
        h.run();
        assert_eq!(h.state().session.tab_count(), 2);
        assert!(h.state().session.tab.terminal.is_some());
        h.state_mut().run("workspace.closeTab", json!({}));
        h.run();
        h.get_by_label("Close anyway").click();
        h.run();
        assert_eq!(h.state().session.tab_count(), 1);
        assert!(h.state().session.tab.terminal.is_none());
        // Once the shell has ended, its tab closes without a word.
        let (dir2, mut h) = shell("ended");
        type_line(&mut h, "exit");
        wait(&mut h, "the end", |h| !h.state().session.tab.terminal.as_ref().unwrap().running());
        h.state_mut().run("workspace.closeTab", json!({}));
        h.run();
        assert_eq!(h.state().session.tab_count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    /// On a phone, the note touched before a terminal was opened and closed (its program running,
    /// "Close anyway") waits for a touch again: the keyboard doesn't pop up over it by itself.
    #[test]
    fn a_closed_terminal_leaves_the_keyboard_to_a_touch_of_the_note() {
        let (dir, mut s) = vault("close-keyboard");
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(900.0, 600.0))
            .with_step_dt(1.0 / 60.0)
            .with_max_steps(240)
            .build_ui_state(
                |ui, app: &mut App| {
                    let ctx = ui.ctx().clone();
                    app.logic(&ctx);
                    app.ui(ui);
                },
                App::new(s).touch_screen(),
            );
        h.run();
        let note = |h: &Harness<'static, App>| h.state().editor.lines.first().map(|l| l.screen_rect().center());
        let at = note(&h).expect("laid out");
        clicks(&mut h, at, 1);
        h.run();
        assert!(h.output().platform_output.ime.is_some(), "touched: asks for the keyboard");
        h.state_mut().run("terminal.setShell", json!({"program": "/bin/sh"}));
        h.state_mut().run("workspace.newTab", json!({}));
        h.run();
        h.get_by_label("Open terminal").click();
        h.step();
        h.step();
        wait(&mut h, "the shell", |h| h.state().session.tab.terminal.as_ref().is_some_and(|t| t.running()));
        type_line(&mut h, "sleep 30");
        wait(&mut h, "sleep", |h| terminal(h).runs_a_program());
        h.state_mut().run("workspace.closeTab", json!({}));
        h.run();
        h.get_by_label("Close anyway").click();
        h.run();
        h.run();
        assert!(h.state().session.tab.terminal.is_none(), "the note's tab shows");
        assert!(h.output().platform_output.ime.is_none(), "the terminal closed: no keyboard over the note");
        let at = note(&h).expect("laid out");
        clicks(&mut h, at, 1);
        h.run();
        assert!(h.output().platform_output.ime.is_some(), "touched again: asks for the keyboard");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_the_window_asks_while_a_shell_runs() {
        let (dir, mut h) = shell("quit");
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        h.run();
        assert!(h.query_by_label("A program is running in a terminal: closing ends it.").is_some());
        h.get_by_label("Close anyway").click();
        h.run();
        assert!(h.state().confirm_close.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
