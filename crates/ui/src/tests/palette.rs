//! The command palette: what it lists, in which order, and what it asks before running.

use super::*;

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
    assert_eq!(h.state().session.habits.recent(), ["format.italic"]);
    // An unreadable file is an empty list, not an error.
    std::fs::write(&file, "not json").unwrap();
    let mut s = Session::new(sample_document());
    s.remember_commands(Some(file));
    assert!(s.habits.recent().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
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
    "embeddings.setRest",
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
    // A board's: its name, a card's text, a column's name.
    "ext.kanban.newBoard",
    "ext.kanban.addCard",
    "ext.kanban.addLane",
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
