//! The settings window, page by page.

use super::*;
use crate::keys::shortcut_name;

#[test]
fn shortcut_names_match_the_registry() {
    assert_eq!(shortcut_name(egui::Key::B, true, false, false), "Mod+B");
    assert_eq!(shortcut_name(egui::Key::S, true, true, false), "Mod+Shift+S");
    assert_eq!(shortcut_name(egui::Key::ArrowUp, false, false, false), "Up");
    assert_eq!(shortcut_name(egui::Key::Comma, true, false, false), "Mod+,");
    assert_eq!(shortcut_name(egui::Key::Backtick, true, true, false), "Mod+Shift+`");
    assert_eq!(shortcut_name(egui::Key::Quote, true, true, false), "Mod+Shift+'");
    // egui's symbol for Minus is the typographic `−`: the registry's is the key's `-`.
    assert_eq!(shortcut_name(egui::Key::Minus, true, false, false), "Mod+-");
    assert_eq!(shortcut_name(egui::Key::Minus, false, false, false), "-");
    let s = Session::new(sample_document());
    assert_eq!(s.by_shortcut(&shortcut_name(egui::Key::Z, true, false, false)).map(|c| c.id), Some("edit.undo"));
}

/// The toolbar: notes, history, the palette, the settings, the view; no theme button. The
/// formatting bar holds the Markdown buttons; Settings › Editor hides it.
#[test]
fn the_formatting_bar_is_hidden_from_the_settings() {
    let mut s = Session::new(sample_document());
    s.run("select.text", &json!({"text": "command"})).unwrap();
    let mut h = harness(s);
    h.run();
    for label in ["New Note", "Undo", "Redo", "Open Command Palette", "Open Settings", "Toggle Reading View"] {
        h.get_by_label(label);
    }
    assert!(h.query_by_label("Toggle Light/Dark Mode").is_none());
    for label in ["Italic", "Heading", "Quote", "Bulleted List", "To-do List", "Code Block", "Insert Wikilink"] {
        h.get_by_label(label);
    }
    h.get_by_label("Italic").click();
    h.run();
    assert!(h.state().session.tab.doc.block(1).is_some_and(|b| b.text.contains("*command*")));
    // Reading view has no use for it: it goes, and comes back with editing (owner's review,
    // 2026-11-04: it showed greyed out).
    h.state_mut().run("workspace.setViewMode", json!({"mode": "reading"}));
    h.run();
    assert!(h.query_by_label("Italic").is_none());
    h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
    h.run();
    h.get_by_label("Italic");
    // Mod+, opens the settings (a command); the Editor section's choice hides the bar.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run();
    assert!(h.state().settings.is_some());
    h.get_by_label("Editor").click();
    h.run();
    h.get_by_value("Above the note").click();
    h.run();
    h.get_by_label("Hidden").click();
    h.run();
    assert!(!h.state().session.appearance.format_bar);
    assert!(h.query_by_label("Italic").is_none());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().settings.is_none());
}

/// Owner's bug (2026-11-04): the settings window is larger than it was (620 points), and it
/// moves by its title and resizes by its corner.
#[test]
fn the_settings_window_is_large_movable_and_resizable() {
    fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, by: egui::Vec2) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.event(egui::Event::PointerMoved(from));
        h.run();
        h.event(button(from, true));
        h.run();
        for i in 1..=4 {
            h.event(egui::Event::PointerMoved(from + by * (i as f32 / 4.0)));
            h.run();
        }
        h.event(button(from + by, false));
        h.run();
    }
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run();
    let id = egui::Id::new(crate::settings::WINDOW_ID);
    let rect = |h: &Harness<'static, App>| h.ctx.memory(|m| m.area_rect(id)).expect("the settings window");
    let first = rect(&h);
    assert!(first.width() > 800.0, "{first:?}");
    assert!(first.max.x <= 900.0 && first.max.y <= 600.0, "{first:?}");
    // Its title bar moves it.
    drag(&mut h, first.left_top() + egui::vec2(200.0, 12.0), egui::vec2(-10.0, -40.0));
    let moved = rect(&h);
    assert!((moved.min.y - first.min.y + 40.0).abs() < 4.0, "{first:?} → {moved:?}");
    assert!((moved.min.x - first.min.x + 10.0).abs() < 4.0, "{first:?} → {moved:?}");
    assert!((moved.width() - first.width()).abs() < 2.0, "{moved:?}");
    // Its bottom-right corner resizes it.
    drag(&mut h, moved.right_bottom() - egui::vec2(2.0, 2.0), egui::vec2(-150.0, -100.0));
    let smaller = rect(&h);
    assert!(smaller.width() < moved.width() - 100.0, "{moved:?} → {smaller:?}");
    assert!(smaller.height() < moved.height() - 60.0, "{moved:?} → {smaller:?}");
    assert!(h.state().settings.is_some());
}

/// A list with labels beside it (the daily notes' formats, each with today's name): the
/// labels show, the chosen one's value runs.
#[test]
fn the_daily_format_is_chosen_by_its_example() {
    let (dir, mut s) = vault("daily-format");
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("tools.pickDailyFormat", json!({}));
    h.run();
    let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone()).unwrap();
    assert!(items[0].starts_with("YYYY-MM-DD — "), "{items:?}");
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().expect("the palette's field").type_text("YYYYMMDD");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.options.daily_format, "YYYYMMDD");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An on/off setting is a switch that shows when it is off too (owner's review, 2026-11-04:
/// an unticked box drew nothing): its track has a colour of its own, the accent when on. A
/// click on the switch or on the setting's name flips it.
#[test]
fn an_off_setting_shows_its_switch() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_by_label("Editor").click();
    h.run();
    use egui_kittest::kittest::NodeT;
    let switch = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Strict line breaks");
    assert_eq!(switch.accesskit_node().toggled(), Some(egui::accesskit::Toggled::False));
    switch.click();
    h.run();
    assert!(h.state().session.options.strict_line_breaks);
    h.get_by_role_and_label(egui::accesskit::Role::Label, "Strict line breaks").click();
    h.run();
    assert!(!h.state().session.options.strict_line_breaks);
    for dark in [false, true] {
        let scheme = if dark { "dark" } else { "light" };
        h.state_mut().run("appearance.setScheme", json!({ "scheme": scheme }));
        h.run();
        let look = &mut h.state_mut().look;
        let dialog = look.style(&[Node::new("palette")]).background;
        let off = look.style(&[Node::new("switch")]);
        let on = look.style(&[Node::with("switch", &["is-enabled"])]);
        assert!(off.background.a > 0 && off.background != dialog, "{scheme}: {:?}", off.background);
        assert!(on.background != off.background && on.color != on.background, "{scheme}");
    }
}

/// What egui fills with its widgets' `bg_fill` (a slider's rail: Settings › Font size) shows
/// on the panels, in both schemes; buttons keep the theme's background (none by default).
#[test]
fn sliders_show_their_rail() {
    for scheme in ["light", "dark"] {
        let mut s = Session::new(sample_document());
        s.run("appearance.setScheme", &json!({ "scheme": scheme })).unwrap();
        let mut h = harness(s);
        h.run();
        let theme = if scheme == "dark" { egui::Theme::Dark } else { egui::Theme::Light };
        let style = h.ctx.style_of(theme);
        let (w, panel) = (style.visuals.widgets.inactive, style.visuals.panel_fill);
        assert!(w.bg_fill.a() > 0 && w.bg_fill != panel, "{scheme}: {:?}", w.bg_fill);
        assert_eq!(w.weak_bg_fill, egui::Color32::TRANSPARENT, "{scheme}: buttons");
    }
}

/// A text setting runs its command when typing ends (Enter), not at each key.
#[test]
fn a_text_setting_runs_its_command_on_enter() {
    let mut h = harness(no_properties());
    h.run();
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_all_by_label("Files and links").next().unwrap().click();
    h.run();
    // The first text field of the section (after the settings' search): the folder for new
    // notes.
    h.get_all_by_role(egui::accesskit::Role::TextInput).nth(1).unwrap().click();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).nth(1).unwrap().type_text("Inbox");
    h.run();
    assert_eq!(h.state().session.options.new_note_folder, "");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.options.new_note_folder, "Inbox");
    assert_eq!(h.state().session.options.new_note_location, pyrite_engine::options::NewNoteLocation::Folder);
}

/// Attachments in a subfolder (Obsidian 1.15.1's choice): the subfolder's name shows under the
/// choice, and typing another keeps the choice.
#[test]
fn the_attachments_subfolder_is_named_under_its_choice() {
    let mut h = harness(no_properties());
    h.run();
    h.state_mut().run("files.setAttachmentFolder", json!({"location": "subfolder"}));
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_all_by_label("Files and links").next().unwrap().click();
    h.run();
    h.get_by_label("Subfolder name");
    // After the settings' search, the folder and the name of new notes: the subfolder's name.
    let field = 3;
    h.get_all_by_role(egui::accesskit::Role::TextInput).nth(field).unwrap().click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_all_by_role(egui::accesskit::Role::TextInput).nth(field).unwrap().type_text("pics");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.options.attachment_folder, "./pics");
}

/// #5: Settings › Appearance has a theme for each scheme; choosing the dark one's sets the
/// dark scheme's theme only.
#[test]
fn the_settings_choose_a_theme_for_each_scheme() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run();
    h.get_by_label("Appearance").click();
    h.run();
    assert!(h.query_by_label("Light theme").is_some() && h.query_by_label("Dark theme").is_some());
    // The dark theme's choice (the light one's comes first), then a dark theme.
    h.get_all_by_value("Pyrite (default)").nth(1).unwrap().click();
    h.run();
    assert!(h.query_by_label("Nocturne").is_some() && h.query_by_label("Ember").is_some());
    h.get_by_label("Nocturne").click();
    h.run();
    let a = &h.state().session.appearance;
    assert_eq!(a.themes.dark.as_ref().map(|t| t.name.as_str()), Some("nocturne"));
    assert!(a.themes.light.is_none());
    assert_eq!(a.scheme(), pyrite_engine::style::Scheme::Dark, "a dark theme shows at once");
}

/// #5: "Adapt to system" follows the system's light or dark, as the window hears it, and egui's
/// own widgets follow the theme.
#[test]
fn the_scheme_follows_the_system() {
    let mut s = Session::new(sample_document());
    s.run("appearance.setScheme", &json!({"scheme": "system"})).unwrap();
    let mut h = harness(s);
    h.input_mut().system_theme = Some(egui::Theme::Dark);
    h.run();
    assert_eq!(h.state().session.appearance.scheme(), pyrite_engine::style::Scheme::Dark);
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);
    h.input_mut().system_theme = Some(egui::Theme::Light);
    h.run();
    assert_eq!(h.state().session.appearance.scheme(), pyrite_engine::style::Scheme::Light);
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    // A fixed scheme stays as it is.
    h.state_mut().session.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
    h.input_mut().system_theme = Some(egui::Theme::Light);
    h.run();
    assert_eq!(h.state().session.appearance.scheme(), pyrite_engine::style::Scheme::Dark);
}

/// #5: the window paints a serif text font in a serif (Libertinus Serif, bundled), and
/// `sans-serif` stays sans.
#[test]
fn a_serif_text_font_is_painted_in_serif() {
    let mut s = Session::new(sample_document());
    let family = |s: &Session, path: &str| {
        let st = s.appearance.inspect(path).unwrap();
        crate::look::family(&st, true)
    };
    let named = |n: &str| egui::FontFamily::Name(n.into());
    assert_eq!(family(&s, "editor > p"), named("sans"));
    s.run("appearance.setFont", &json!({"role": "text", "family": "Libertinus Serif"})).unwrap();
    assert_eq!(family(&s, "editor > p"), named("serif"));
    assert_eq!(family(&s, "editor > p > strong"), named("serif-bold"));
    assert_eq!(family(&s, "editor > p > em"), named("serif-italic"));
    // The interface keeps its own font.
    assert_eq!(family(&s, "statusbar"), named("sans"));
    // A serif theme font without a bundled name still finds the serif.
    s.run("appearance.setTheme", &json!({"css": ":root { --font-text: Georgia, serif }"})).unwrap();
    s.run("appearance.setFont", &json!({"role": "text"})).unwrap();
    assert_eq!(family(&s, "editor > p"), named("serif"));
}

/// Settings › Appearance lists each role's fonts in the order tried (#35, M29, as Obsidian's):
/// "+ Add font…" offers the families by name, a pick goes last in the list; none listed, the
/// theme's own is said.
#[test]
fn the_fonts_are_ordered_lists() {
    use pyrite_engine::appearance::FontRole;
    // The system's fonts' names are drawn by a thread, each a repaint: steps, not runs.
    let mut h = Harness::builder().with_size(egui::vec2(900.0, 600.0)).with_max_steps(64).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(Session::new(sample_document())),
    );
    let at = crate::settings::Dialog::at(&h.state().session, "textFont");
    h.state_mut().settings = Some(at);
    h.run();
    assert_eq!(h.get_all_by_label("Theme default").count(), 3, "three roles, none listed");
    let add = |h: &mut Harness<'static, App>, family: &str| {
        // The text font's: the second list.
        h.get_all_by_label("+ Add font…").nth(1).unwrap().scroll_to_me();
        h.run();
        h.get_all_by_label("+ Add font…").nth(1).unwrap().click();
        h.run();
        h.event(egui::Event::Text(family.to_string()));
        h.run();
        h.get_by_label(family).scroll_to_me();
        h.run();
        h.get_by_label(family).click();
        h.run();
    };
    add(&mut h, "Libertinus Serif");
    add(&mut h, "Liberation Mono");
    let fonts = |h: &Harness<'static, App>| h.state().session.appearance.settings.fonts(FontRole::Text).to_vec();
    assert_eq!(fonts(&h), ["Libertinus Serif", "Liberation Mono"]);
    assert_eq!(h.get_all_by_label("Theme default").count(), 2);
    // The second moved up: first.
    h.get_all_by_label("Move up").last().unwrap().scroll_to_me();
    h.run();
    h.get_all_by_label("Move up").last().unwrap().click();
    h.run();
    assert_eq!(fonts(&h), ["Liberation Mono", "Libertinus Serif"]);
}

/// Settings › CSS snippets lists the files of the folder; a switch turns one on, which the
/// theme shows, and off.
#[test]
fn the_settings_list_the_snippets_with_a_switch_each() {
    let (dir, s) = vault("snippets");
    let folder = dir.join(".pyrite/snippets");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("wide.css"), "editor { max-width: none }").unwrap();
    let mut h = harness(s);
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_all_by_label("CSS snippets").next().unwrap().click();
    h.run();
    h.get_by_label("Reload CSS Snippets");
    h.get_all_by_label("wide").next().unwrap().click();
    h.run();
    assert_eq!(h.state().session.appearance.snippet_list(), vec![("wide".to_string(), true)]);
    h.get_all_by_label("wide").next().unwrap().click();
    h.run();
    assert_eq!(h.state().session.appearance.snippet_list(), vec![("wide".to_string(), false)]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Search the Settings opens them on their search field: the settings of every section that
/// match show, under their section's name, and work there; a section clicked ends the search.
#[test]
fn the_settings_are_searched_in_their_window() {
    let (dir, s) = vault("settings-search");
    let mut h = harness(s);
    h.state_mut().run("workspace.searchSettings", json!({}));
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).next().unwrap().type_text("merging");
    h.run();
    h.get_by_label("Text position when merging");
    assert!(h.query_by_label("Reopen tabs at startup").is_none());
    h.state_mut().run("workspace.searchSettings", json!({"query": "startup"}));
    h.run();
    h.get_all_by_label("Reopen tabs at startup").next().unwrap().click();
    h.run();
    assert!(!h.state().session.options.restore_tabs);
    h.get_all_by_label("Editor").next().unwrap().click();
    h.run();
    assert!(h.query_by_label("Reopen tabs at startup").is_none());
    h.get_by_label("Default view");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a phone (owner's bug, 2026-12-15), typing in the settings' search field keeps the field
/// and the keyboard: the settings that match show, in whichever section they are, and the
/// others don't; clearing the field brings the list of sections back.
#[test]
fn on_a_phone_the_settings_search_filters_in_place() {
    let (dir, mut s) = vault("settings-search-phone");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(412.0, 900.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    // The settings' field, under the window's title (the note's title is another field).
    h.get_all_by_role(egui::accesskit::Role::TextInput).find(|n| n.rect().top() < 70.0).unwrap().click();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).find(|n| n.rect().top() < 70.0).unwrap().type_text("vim");
    h.run();
    assert!(h.ctx.egui_wants_keyboard_input(), "the field keeps its focus");
    assert!(h.output().platform_output.ime.is_some(), "the keyboard stays up");
    h.get_by_label("Keymap");
    assert!(h.query_by_label("Reopen tabs at startup").is_none(), "an unrelated setting is not shown");
    for _ in 0..3 {
        h.key_press(Key::Backspace);
        h.run();
    }
    assert!(h.query_by_label("Keymap").is_none(), "cleared: the list of sections is back");
    h.get_by_label("Editor");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings › File recovery › Clear history (#35, M33): the first click only arms the button,
/// which says so; the second clears the vault's snapshots.
#[test]
fn clear_history_asks_for_a_second_click() {
    let (dir, mut s) = vault("settings-clear-history");
    s.snapshots = Some(dir.join(".cache/recovery"));
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("recovery.snapshot", &json!({})).unwrap();
    let count = |h: &Harness<'static, App>| pyrite_engine::recovery::list(&h.state().session, &dir.join("A.md")).len();
    let mut h = harness(s);
    h.state_mut().run("workspace.searchSettings", json!({"query": "clear history"}));
    h.run();
    h.get_by_label("Clear").click();
    h.run();
    assert_eq!(count(&h), 1, "one click: nothing cleared yet");
    h.get_by_label("Click again to clear").click();
    h.run();
    assert_eq!(count(&h), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings › Hotkeys' filters, as Obsidian's (#35, M31): chips for the commands with a key,
/// with one the user chose, without one; ⌨ then a key shows the commands that key runs.
#[test]
fn the_hotkeys_are_filtered_by_their_keys() {
    let mut h = harness(no_properties());
    h.state_mut().session.run("hotkeys.set", &json!({"command": "recovery.list", "key": "Mod+Alt+Shift+9"})).unwrap();
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_all_by_label("Hotkeys").next().unwrap().click();
    h.run();
    let shows = |h: &Harness<'static, App>, label: &str| h.query_all_by_label(label).next().is_some();
    // (Only the rows in view are drawn, and the two are far down the whole list: they are
    // looked for in the lists filtered.)
    h.get_by_label("Assigned by me").click();
    h.run();
    assert!(shows(&h, "Open Local History") && !shows(&h, "Find in File"));
    h.get_by_label("Unassigned").click();
    h.run();
    assert!(!shows(&h, "Find in File") && !shows(&h, "Open Local History"));
    h.get_by_label("All").click();
    h.run();
    // By key: Mod+F runs Find in File.
    h.get_by_label("⌨").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    assert!(shows(&h, "Find in File") && !shows(&h, "Open Local History"), "only what the key runs");
    assert!(h.state().settings.is_some(), "the key didn't close or run anything");
    h.get_by_label("⌨").click();
    h.run();
    h.get_by_label("Assigned by me").click();
    h.run();
    assert!(shows(&h, "Open Local History"), "the key no longer filters");
}

/// Settings › Hotkeys: a click on a command's key, then the keys: they run it, the menus and
/// the palette name them. Escape stops listening without closing the window; a key another
/// command has is given only after asking.
#[test]
fn a_hotkey_is_chosen_in_the_settings() {
    let mut h = harness(no_properties());
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    h.get_all_by_label("Hotkeys").next().unwrap().click();
    h.run();
    // The hotkeys' filter (the settings' search field comes first).
    let field = h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap();
    field.focus();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("bold");
    h.run();

    // Listening, then Escape: the window stays.
    let key = crate::bars::key_label("Mod+B");
    h.get_by_label(&key).click();
    h.run();
    h.get_by_label("Press the keys… Esc to cancel");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().settings.is_some());
    h.get_by_label(&key);

    // A key of its own.
    h.get_by_label(&key).click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::K);
    h.run();
    assert_eq!(h.state().session.by_shortcut("Mod+Alt+K").map(|c| c.id), Some("format.bold"));
    h.get_by_label(&crate::bars::key_label("Mod+Alt+K"));

    // A key that is taken: nothing changes until asked.
    h.get_by_label(&crate::bars::key_label("Mod+Alt+K")).click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::I);
    h.run();
    h.get_by_label("Already used by Italic");
    assert_eq!(h.state().session.by_shortcut("Mod+I").map(|c| c.id), Some("format.italic"));
    h.get_by_label("Reassign").click();
    h.run();
    assert_eq!(h.state().session.by_shortcut("Mod+I").map(|c| c.id), Some("format.bold"));

    // Reset gives the default key back.
    h.get_by_label("Reset").click();
    h.run();
    assert_eq!(h.state().session.by_shortcut("Mod+B").map(|c| c.id), Some("format.bold"));

    // `+`: a key more, the command's own kept (Bold's row comes first).
    h.get_all_by_label("+").next().unwrap().click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::J);
    h.run();
    let s = &h.state().session;
    assert_eq!(s.by_shortcut("Mod+Alt+J").map(|c| c.id), Some("format.bold"));
    assert_eq!(s.by_shortcut("Mod+B").map(|c| c.id), Some("format.bold"));
    h.get_by_label(&crate::bars::key_label("Mod+Alt+J"));
}

/// A list of commands in the settings (#35, M2, M4, M15): a row each, moved or removed; a
/// command added, found by its name.
#[test]
fn a_list_of_commands_is_ordered_from_the_settings() {
    let mut s = Session::new(sample_document());
    s.run("workspace.setPinnedCommands", &json!({"items": ["file.new", "graph.open"]})).unwrap();
    let mut h = harness(s);
    h.state_mut().run("workspace.setPinnedCommands", json!({}));
    h.run();
    let pinned = |h: &Harness<'static, App>| h.state().session.appearance.pinned_commands.clone();
    h.get_all_by_label("Move up").last().unwrap().click();
    h.run();
    assert_eq!(pinned(&h), ["graph.open", "file.new"]);
    h.get_all_by_label("Remove").next().unwrap().click();
    h.run();
    assert_eq!(pinned(&h), ["file.new"]);
    h.get_by_label("+ Add command…").click();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("open graph");
    h.run();
    // The ribbon has its button too: the settings' row is drawn over it.
    h.get_all_by_label("Open Graph").last().unwrap().click();
    h.run();
    assert_eq!(pinned(&h), ["file.new", "graph.open"]);
}

/// On a phone the settings fill the screen, one page at a time, as Obsidian's: the sections,
/// then the one touched under a line that goes back; Back goes to the list, then closes.
#[test]
fn a_phones_settings_show_one_page_at_a_time() {
    let mut h = narrow_harness(Session::new(pyrite_engine::model::Document::new()));
    h.run();
    h.state_mut().run("workspace.openSettings", json!({}));
    h.run();
    let search = h.get_by_role(egui::accesskit::Role::TextInput).rect();
    assert!(search.width() > 300.0, "the list takes the width: {search:?}");
    assert!(h.query_by_label("Readable line length").is_none(), "no section's settings yet");
    h.get_all_by_label("Files and links").next().unwrap().click();
    h.run();
    assert!(h.query_all_by_label("Files and links").next().is_some(), "its title");
    assert!(h.query_by_label("General").is_none(), "the list is gone");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.state().settings.is_some() && h.query_by_label("General").is_some(), "back to the list");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.state().settings.is_none(), "then closed");
}
