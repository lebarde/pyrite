//! Terminals in tabs (`terminal.*`): where one opens, what it runs, the settings, and closing a
//! tab (or the others) while its program runs.

use std::path::PathBuf;

use pyrite_model::Document;
use serde_json::{Value, json};

use crate::terminal::{Settings, StartIn};
use crate::{CmdError, FileAccess, Session};

/// A vault with a note in a folder, open in the active tab.
fn vault(name: &str) -> (PathBuf, Session) {
    let dir = std::env::temp_dir().join(format!("pyrite-terminal-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Projects")).unwrap();
    std::fs::write(dir.join("Projects/Plan.md"), "# Plan\n").unwrap();
    // As the system names it (macOS's temporary folder is a link, Windows' a short name).
    let dir = crate::fsys::canonicalize(&dir).unwrap();
    let mut s = Session::new(Document::new());
    s.access = FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Projects/Plan.md"})).unwrap();
    (dir, s)
}

/// Where the system lets no app start programs (iOS), no terminal opens, in a new tab or in an
/// empty one: the commands are refused, and the window leaves them out of its menus.
#[test]
fn where_the_system_lets_no_app_start_programs_no_terminal_opens() {
    let (dir, mut s) = vault("no-system");
    s.terminal = false;
    let tabs = s.tab_count();
    let refused = s.run("terminal.open", &json!({})).unwrap_err();
    assert!(matches!(refused, CmdError::Disabled(_)), "{refused:?}");
    assert!(s.run("terminal.openHere", &json!({})).is_err());
    assert_eq!(s.tab_count(), tabs, "no tab");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_terminal_always_opens_a_new_tab_in_the_vaults_folder() {
    let (dir, mut s) = vault("open");
    let before = s.tab_count();
    let r = s.run("terminal.open", &json!({})).unwrap();
    assert_eq!(s.tab_count(), before + 1);
    assert_eq!(r["folder"], json!(dir));
    let t = &s.tabs()[s.active_tab()];
    assert!(t.terminal && !t.running && !t.empty, "{t:?}");
    assert!(!t.title.is_empty(), "the shell's name");
    // From a terminal, another one opens beside it too.
    s.run("terminal.open", &json!({})).unwrap();
    assert_eq!(s.tab_count(), before + 2);
    // An empty tab too: Open Terminal never takes the tab it is run from.
    s.run("workspace.newTab", &json!({})).unwrap();
    s.run("terminal.open", &json!({})).unwrap();
    assert_eq!(s.tab_count(), before + 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_empty_tab_becomes_a_terminal() {
    let (dir, mut s) = vault("here");
    let e = s.run("terminal.openHere", &json!({})).unwrap_err();
    assert!(matches!(e, CmdError::Disabled(_)), "a note's tab isn't empty: {e}");
    s.run("workspace.newTab", &json!({})).unwrap();
    let n = s.tab_count();
    s.run("terminal.openHere", &json!({})).unwrap();
    assert_eq!(s.tab_count(), n, "the same tab");
    assert!(s.tab.terminal.is_some() && !s.tab_is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_starting_folder_follows_the_settings() {
    let (dir, mut s) = vault("start");
    s.run("terminal.setStartFolder", &json!({"start": "note"})).unwrap();
    assert_eq!(s.launch().cwd, Some(dir.join("Projects")), "the open note's folder");
    s.run("terminal.setStartFolder", &json!({"start": "folder", "folder": "Projects"})).unwrap();
    assert_eq!(s.launch().cwd, Some(dir.join("Projects")), "a folder of the vault");
    let elsewhere = std::env::temp_dir();
    s.run("terminal.setStartFolder", &json!({"folder": elsewhere})).unwrap();
    assert_eq!(s.launch().cwd, Some(elsewhere), "an absolute folder");
    // The note's folder is read before the new tab hides the note.
    s.run("terminal.setStartFolder", &json!({"start": "note"})).unwrap();
    let r = s.run("terminal.open", &json!({})).unwrap();
    assert_eq!(r["folder"], json!(dir.join("Projects")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_shell_and_its_environment_are_the_settings() {
    let mut s = Session::new(Document::new());
    assert_eq!(s.launch().program, None, "the system's own shell");
    s.run("terminal.setShell", &json!({"program": " /bin/zsh ", "args": ["-l"]})).unwrap();
    s.run("terminal.setEnvironment", &json!({"variables": ["EDITOR=vim", "not a variable", "X=a=b"]})).unwrap();
    let launch = s.launch();
    assert_eq!((launch.program.as_deref(), launch.args.as_slice()), (Some("/bin/zsh"), ["-l".to_string()].as_slice()));
    assert_eq!(launch.env, vec![("EDITOR".into(), "vim".into()), ("X".into(), "a=b".into())]);
    // Arguments go with a program named only.
    s.run("terminal.setShell", &json!({"program": ""})).unwrap();
    assert_eq!((s.launch().program, s.launch().args), (None, Vec::new()));
}

#[test]
fn opening_a_note_from_a_terminal_opens_it_beside() {
    let (dir, mut s) = vault("beside");
    s.run("terminal.open", &json!({})).unwrap();
    let n = s.tab_count();
    s.run("file.open", &json!({"path": "Projects/Plan.md", "newTab": false})).unwrap();
    assert_eq!(s.tab_count(), n, "the note's own tab, already open");
    s.run("terminal.open", &json!({})).unwrap();
    s.run("file.new", &json!({"newTab": false})).unwrap();
    assert_eq!(s.tab_count(), n + 2, "a new note beside the terminal");
    assert_eq!(s.tabs().iter().filter(|t| t.terminal).count(), 2, "both terminals stay");
    s.run("graph.openGlobal", &json!({})).unwrap();
    assert_eq!(s.tabs().iter().filter(|t| t.terminal).count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn terminals_are_not_saved_with_the_tabs() {
    let (dir, mut s) = vault("saved");
    s.run("terminal.open", &json!({})).unwrap();
    let saved = crate::tabs::saved::current(&s, false);
    assert_eq!(saved.tabs.len(), 1, "the note alone: {saved:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_are_checked_and_kept_for_the_user() {
    let dir = std::env::temp_dir().join(format!("pyrite-terminal-profile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(Document::new());
    s.terminals.keep_in(dir.clone());
    for (id, params) in [
        ("terminal.setFontSize", json!({"size": 14})),
        ("terminal.setLineHeight", json!({"value": 1.25})),
        ("terminal.setPadding", json!({"value": 10})),
        ("terminal.setScrollback", json!({"value": 2000})),
        ("terminal.setCursor", json!({"shape": "bar", "blink": true})),
        ("terminal.setBell", json!({"bell": "none"})),
        ("terminal.setCopyOnSelect", json!({"value": true})),
        ("terminal.setOptionAsMeta", json!({})),
        ("terminal.setColor", json!({"slot": "brightRed", "color": "#FF0011"})),
        ("terminal.setFont", json!({"families": ["  ", "Liberation Mono"]})),
    ] {
        s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    let mut again = Session::new(Document::new());
    again.terminals.keep_in(dir.clone());
    let t = again.terminals.settings.clone();
    assert_eq!((t.font_size, t.line_height, t.padding, t.scrollback), (Some(14.0), 1.25, 10.0, 2000));
    assert!(t.blink && t.copy_on_select && t.option_as_meta);
    assert_eq!(t.color(crate::terminal::Slot::BrightRed), Some("#ff0011"));
    assert_eq!(t.fonts, vec!["Liberation Mono".to_string()]);
    // Out of bounds, or not a colour: refused, nothing changed.
    for (id, params) in [
        ("terminal.setFontSize", json!({"size": 200})),
        ("terminal.setLineHeight", json!({"value": 0})),
        ("terminal.setScrollback", json!({"value": 1e9})),
        ("terminal.setColor", json!({"slot": "red", "color": "red"})),
        ("terminal.setShell", json!({"program": "x".repeat(crate::terminal::MAX_TEXT + 1)})),
    ] {
        assert!(matches!(again.run(id, &params), Err(CmdError::Params(_))), "{id} {params}");
    }
    assert_eq!(again.terminals.settings, t);
    // None: back to the theme's.
    again.run("terminal.setColor", &json!({"slot": "brightRed"})).unwrap();
    again.run("terminal.setFontSize", &json!({})).unwrap();
    assert_eq!((again.terminals.settings.colors.len(), again.terminals.settings.font_size), (0, None));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_settings_section_lists_every_setting() {
    let mut s = Session::new(Document::new());
    let section = |s: &Session| -> Value {
        let desc = crate::cmd::settings::describe(s);
        desc["sections"].as_array().unwrap().iter().find(|sec| sec["id"] == "terminal").unwrap().clone()
    };
    let ids = |sec: &Value| -> Vec<String> {
        sec["settings"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect()
    };
    let rows = ids(&section(&s));
    for id in ["terminalShell", "terminalArgs", "terminalStart", "terminalEnv", "terminalFont", "terminalFontSize"] {
        assert!(rows.contains(&id.to_string()), "{id}");
    }
    assert_eq!(rows.iter().filter(|r| r.starts_with("terminalColor:")).count(), 20, "16 colours, and 4 more");
    assert!(!rows.contains(&"terminalFolder".to_string()), "no folder to name");
    s.run("terminal.setStartFolder", &json!({"start": "folder"})).unwrap();
    assert!(ids(&section(&s)).contains(&"terminalFolder".to_string()));
    let red = section(&s)["settings"].as_array().unwrap().iter().find(|r| r["id"] == "terminalColor:red").cloned();
    assert_eq!(red.map(|r| r["var"].clone()), Some(json!("--terminal-red")), "the theme's colour, named");
    assert_eq!(StartIn::default(), StartIn::Vault);
    assert_eq!(Settings::default().scrollback, 10_000);
}

/// Closing a tab while its terminal's program runs asks first: the command wants `discard`.
#[cfg(unix)]
mod running {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::*;

    /// Start the active tab's terminal on `script`.
    fn start(s: &mut Session, script: &str) {
        s.run("terminal.setShell", &json!({"program": "/bin/sh", "args": ["-c", script]})).unwrap();
        s.run("terminal.open", &json!({})).unwrap();
        let t = s.tab.terminal.as_ref().unwrap();
        let options = s.terminal_options(&t.launch);
        t.start(&options, pyrite_terminal::Size::default(), Arc::new(|| {})).unwrap();
    }

    fn wait(s: &Session, done: impl Fn(&Session) -> bool) {
        let start = Instant::now();
        while !done(s) {
            assert!(start.elapsed() < Duration::from_secs(10), "timed out");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn closing_a_running_terminal_wants_discard() {
        let mut s = Session::new(Document::new());
        start(&mut s, "sleep 30");
        assert_eq!(s.running_terminals(), 1);
        let n = s.tab_count();
        let e = s.run("workspace.closeTab", &json!({})).unwrap_err();
        assert!(e.to_string().contains("discard"), "{e}");
        assert_eq!(s.tab_count(), n, "still open");
        s.run("workspace.closeTab", &json!({"discard": true})).unwrap();
        assert_eq!((s.tab_count(), s.running_terminals()), (n - 1, 0));
    }

    #[test]
    fn a_terminal_whose_program_ended_closes_without_asking() {
        let mut s = Session::new(Document::new());
        start(&mut s, "exit 0");
        wait(&s, |s| s.running_terminals() == 0);
        assert!(s.tabs()[s.active_tab()].terminal);
        s.run("workspace.closeTab", &json!({})).unwrap();
    }

    #[test]
    fn closing_the_other_tabs_asks_for_their_running_terminals() {
        let mut s = Session::new(Document::new());
        start(&mut s, "sleep 30");
        let terminal = s.active_tab();
        s.run("workspace.newTab", &json!({})).unwrap();
        let e = s.run("workspace.closeOtherTabs", &json!({})).unwrap_err();
        assert!(e.to_string().contains("discard"), "{e}");
        let e = s.run("workspace.closeTab", &json!({"index": terminal})).unwrap_err();
        assert!(e.to_string().contains("discard"), "a parked one too: {e}");
        assert_eq!(s.running_terminals(), 1);
        s.run("workspace.closeOtherTabs", &json!({"discard": true})).unwrap();
        assert_eq!((s.tab_count(), s.running_terminals()), (1, 0));
    }
}
