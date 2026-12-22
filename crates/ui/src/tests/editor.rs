//! Writing in a note: the caret, several cursors, the clipboard, folding, spelling, and the
//! menus that insert.

use super::*;

/// The toolbar runs commands: click Bold through the accessibility tree, check the session.
#[test]
fn clicking_bold_runs_format_bold() {
    let mut s = Session::new(sample_document());
    s.run("select.text", &json!({"text": "command"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_all_by_label("Bold").last().expect("the menu row").click();
    h.run();
    // Inline formatting is Markdown text: the markers are in the block's text.
    assert!(h.state().session.tab.doc.block(1).is_some_and(|b| b.text.contains("**command**")));
    assert!(h.state().session.can_undo());
}

/// Live Preview: a click on a checkbox toggles that item, the caret stays where it was.
#[test]
fn clicking_a_checkbox_toggles_the_task() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("intro\n- [ ] buy milk").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let p = h.state().editor.checkbox_center(1).expect("the box is drawn");
    click(&mut h, p);
    assert_eq!(h.state().session.tab.doc.plain_text(), "intro\n- [x] buy milk");
    assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(0, 0));
}

/// Unchanged blocks are not laid out again: a frame with nothing new lays out nothing.
#[test]
fn unchanged_lines_come_from_the_layout_cache() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.step();
    assert_eq!(h.state().editor.laid_out, 0);
    // The caret moves: the line it leaves and the line it reaches change view.
    h.state_mut().session.run("caret.docEnd", &json!({})).unwrap();
    h.step();
    assert_eq!(h.state().editor.laid_out, 2);
    // Typing: the edited line only.
    h.state_mut().session.run("text.insert", &json!({"text": "!"})).unwrap();
    h.step();
    assert_eq!(h.state().editor.laid_out, 1);
}

/// Owner's bug « Right-click menu on selected text »: a right click on the
/// selection opens the editor's menu (links, Format, Paragraph, Insert, clipboard) and its
/// rows run on the selection; a right click elsewhere moves the caret first.
#[test]
fn a_right_click_in_the_note_opens_the_editor_menu() {
    let (dir, mut s) = vault("editor-menu");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("select.text", &json!({"text": "alpha"})).unwrap();
    let mut h = harness(s);
    h.run();
    let secondary = |h: &mut Harness<'static, App>, p: egui::Pos2| {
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
    let line = h.state().editor.lines.iter().find(|l| l.block == 1).map(|l| l.screen_rect()).expect("alpha");
    secondary(&mut h, egui::pos2(line.left() + 12.0, line.center().y));
    assert!(!h.state().session.tab.sel.is_collapsed(), "the selection stays");
    for label in ["Add link", "Add external link", "Format", "Paragraph", "Insert", "Cut", "Copy", "Paste"] {
        h.get_by_label(label);
    }
    h.get_by_label("Format").hover();
    h.run();
    h.get_all_by_label("Bold").last().expect("the menu row").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\n**alpha**");
    // Outside the selection: the caret moves there, nothing is selected.
    let heading = h.state().editor.lines.iter().find(|l| l.block == 0).map(|l| l.screen_rect()).expect("A");
    secondary(&mut h, egui::pos2(heading.right() - 4.0, heading.center().y));
    assert!(h.state().session.tab.sel.is_collapsed());
    assert!(h.query_by_label("Add link").is_none());
    h.get_by_label("Format");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Typing `[[` lists the notes; typing narrows them, Down and Enter write the link;
/// Escape closes the list and Enter is a line break again.
#[test]
fn typing_a_link_offers_the_notes() {
    let (dir, mut s) = vault("suggest");
    std::fs::write(dir.join("Bravo.md"), "").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.event(egui::Event::Text(" [[".into()));
    h.run();
    assert!(h.state().suggest.is_open());
    h.event(egui::Event::Text("b".into()));
    h.run();
    let names: Vec<String> = h.state().suggest.items.iter().map(|i| i.name.clone()).collect();
    assert_eq!(names, ["B", "Bravo"]);
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha [[Bravo]]");
    assert!(!h.state().suggest.is_open());

    h.event(egui::Event::Text(" [[".into()));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().suggest.is_open());
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha [[Bravo]] [[\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Insert Template from the palette lists the templates; Enter on one inserts it.
#[test]
fn insert_template_offers_the_templates() {
    let (dir, mut s) = vault("templates");
    std::fs::create_dir_all(dir.join("Templates")).unwrap();
    std::fs::write(dir.join("Templates/Daily.md"), "## {{title}}\n").unwrap();
    std::fs::write(dir.join("Templates/Meeting.md"), "meeting\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("templates.setFolder", &json!({"folder": "Templates"})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("tools.insertTemplate", json!({}));
    h.run();
    let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone());
    assert_eq!(items, Some(vec!["Daily".to_string(), "Meeting".to_string()]));
    // The palette's field (the note's title is a text field too).
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().expect("the palette's field").type_text("ting");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette.is_none());
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalphameeting");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The release notes open in a window of their own; the footnotes in the right panel, a click
/// on one going to it; the context menu at the caret from the keyboard, Escape closing it.
#[test]
fn release_notes_footnotes_and_the_caret_menu_show() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("Text[^a].\n\n[^a]: The note.").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("app.releaseNotes", json!({"count": 3}));
    h.run();
    assert!(h.query_by_label("Release Notes").is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().release_notes.is_none());

    h.state_mut().run("workspace.showFootnotes", json!({}));
    h.run();
    h.get_by_label("1. The note.").click();
    h.run();
    assert_eq!(h.state().session.tab.sel.focus.block, 2);

    h.state_mut().run("editor.contextMenu", json!({}));
    h.run();
    h.run();
    assert!(h.state().editor.caret_menu.is_open());
    assert!(h.query_by_label("Copy link to block").is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().editor.caret_menu.is_open());
}

/// Owner's bug: Down moves to the next visual row, and Up comes back.
#[test]
fn up_and_down_move_the_caret_between_lines() {
    let mut s = Session::new(sample_document());
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 3}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(h.state().session.tab.sel.focus.block, 2);
    h.key_press(Key::ArrowUp);
    h.run();
    assert_eq!(h.state().session.tab.sel.focus.block, 1);
    assert_eq!(h.state().session.tab.sel.focus.off, 3);
}

/// Owner's request (2026-12-10): Home and End go to the ends of the caret's row on screen
/// in a line shown on several; on its first row, Home goes to the first word past the list's
/// mark, then to the line's start.
#[test]
fn home_and_end_go_to_the_ends_of_the_row_on_screen() {
    let line = format!("- {}end", "word ".repeat(80));
    let mut s = Session::new(pyrite_engine::model::Document::from_text(&line).unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let off = |h: &Harness<'static, App>| h.state().session.tab.sel.focus.off;
    let press = |h: &mut Harness<'static, App>, key| {
        h.key_press(key);
        h.run();
    };
    press(&mut h, Key::End);
    let row_end = off(&h);
    assert!(row_end < line.len(), "the first row's end, not the line's: {row_end}");
    assert_eq!(line.get(row_end..=row_end), Some(" "), "before the space the row breaks after");
    press(&mut h, Key::End);
    assert_eq!(off(&h), row_end, "End again stays");
    press(&mut h, Key::Home);
    assert_eq!(off(&h), 2, "the first word");
    press(&mut h, Key::Home);
    assert_eq!(off(&h), 0, "the line's start");
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.run();
    press(&mut h, Key::Home);
    let row_start = off(&h);
    assert!(
        row_start > row_end && line.get(row_start - 1..row_start) == Some(" "),
        "the last row's start: {row_start}"
    );
    press(&mut h, Key::Home);
    assert_eq!(off(&h), row_start, "Home again stays on the row");
    press(&mut h, Key::End);
    assert_eq!(off(&h), line.len(), "the last row ends with the line");
}

/// Owner's bug: Ctrl+arrows move by word and paragraph, Ctrl+Shift extends, Ctrl+Backspace
/// and Ctrl+Delete delete a word.
#[test]
fn ctrl_keys_move_and_delete_by_word_and_paragraph() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("one two three\n\nnext para").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let focus = |h: &egui_kittest::Harness<'_, App>| h.state().session.tab.sel.focus;
    // Words take Ctrl, or Option on a Mac, where Cmd+arrows go to the ends of the line.
    let word = if cfg!(target_os = "macos") { Modifiers::ALT } else { Modifiers::COMMAND };
    h.key_press_modifiers(word, Key::ArrowRight);
    h.run();
    assert_eq!((focus(&h).block, focus(&h).off), (0, 3));
    h.key_press_modifiers(word | Modifiers::SHIFT, Key::ArrowRight);
    h.run();
    assert_eq!(h.state().session.selected_text(), " two");
    h.key_press_modifiers(word, Key::ArrowLeft);
    h.run();
    assert_eq!((focus(&h).block, focus(&h).off), (0, 4));
    h.key_press_modifiers(Modifiers::COMMAND, Key::ArrowDown);
    h.run();
    assert_eq!((focus(&h).block, focus(&h).off), (2, 0));
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowUp);
    h.run();
    assert_eq!((focus(&h).block, focus(&h).off), (0, 0));
    assert_eq!(h.state().session.tab.sel.anchor.block, 2);
    h.key_press(Key::ArrowLeft);
    h.run();
    h.key_press_modifiers(word, Key::Delete);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), " two three\n\nnext para");
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.run();
    h.key_press_modifiers(word, Key::Backspace);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), " two three\n\nnext ");
}

/// A long note lays out only what is in view, with the caret's surroundings; the caret still
/// reaches its end, Page Down goes through it a page at a time, and the view follows.
#[test]
fn a_long_note_lays_out_only_what_is_in_view() {
    let text: String = (0..5_000).map(|i| format!("Line {i} with **some** words\n")).collect();
    let mut h = harness(Session::new(pyrite_engine::model::Document::from_text(&text).unwrap()));
    h.run();
    let placed = h.state().editor.lines.len();
    assert!((1..400).contains(&placed), "{placed} lines placed for a view of 600 points");
    assert_eq!(h.state().editor.lines.first().map(|l| l.block), Some(0));
    // To the end: the last line is placed and shown.
    h.state_mut().session.run("caret.docEnd", &json!({})).unwrap();
    h.state_mut().editor.reveal = true;
    h.run();
    let last = h.state().session.tab.doc.blocks.len() - 1;
    let line = h.state().editor.lines.iter().find(|l| l.block == last).map(|l| l.screen_rect()).expect("placed");
    assert!(line.top() >= 0.0 && line.bottom() <= 600.0, "the last line is in view: {line:?}");
    assert!(h.state().editor.lines.len() < 400);
    // Back to the top, then Page Down a few times: each page moves the caret down by a view.
    h.state_mut().session.run("caret.docStart", &json!({})).unwrap();
    h.state_mut().editor.reveal = true;
    h.run();
    let mut before = 0;
    for _ in 0..3 {
        h.key_press(Key::PageDown);
        h.run();
        let now = h.state().session.tab.sel.focus.block;
        assert!(now > before + 5, "Page Down went from line {before} to {now}");
        before = now;
    }
}

/// Typing in a plain line keeps the note's structure (it costs no new one); a line that
/// changes it (a fence opened) makes it again: the lines below become code.
#[test]
fn typing_in_a_long_note_follows_its_structure() {
    let text: String = (0..3_000).map(|i| format!("Line {i}\n")).collect();
    let mut h = harness(Session::new(pyrite_engine::model::Document::from_text(&text).unwrap()));
    h.run();
    h.state_mut().session.run("select.set", &json!({"anchor": {"block": 3, "off": 0}})).unwrap();
    h.state_mut().session.run("text.insert", &json!({"text": "plain "})).unwrap();
    h.run();
    let shown = |h: &Harness<'static, App>, b: usize| {
        h.state().editor.lines.iter().find(|l| l.block == b).map(|l| l.shown_text().to_string())
    };
    assert_eq!(shown(&h, 3).as_deref(), Some("plain Line 3"));
    // A fence opened on line 3 in Reading view: line 5 is code now (its text as is).
    h.state_mut().session.run("select.set", &json!({"anchor": {"block": 3, "off": 0}})).unwrap();
    h.state_mut().session.run("text.insert", &json!({"text": "```\n"})).unwrap();
    h.state_mut().session.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    h.run();
    assert_eq!(shown(&h, 3), None, "a fence line is hidden in Reading view");
    assert_eq!(shown(&h, 5).as_deref(), Some("Line 4"));
    let family =
        |b: usize| h.state().editor.lines.iter().find(|l| l.block == b).map(|l| l.style().font_family.clone()).unwrap();
    assert_ne!(family(5), family(1), "the lines after the fence are code");
}

/// Owner's bug (2026-11-03): Reading view took Backspace, Delete, Enter, formatting and Undo
/// from the keyboard. The window doesn't change the note there; the commands still run for
/// agents and the command line.
#[test]
fn reading_view_doesnt_edit_the_note() {
    let mut s = Session::new(sample_document());
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let before = s.tab.doc.plain_text();
    let mut h = harness(s);
    h.run();
    for key in [Key::Backspace, Key::Delete, Key::Enter] {
        h.key_press(key);
        h.run();
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::B);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    h.state_mut().run("format.bold", json!({}));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), before);
    // The engine itself still edits in Reading view (CLI, agents).
    h.state_mut().session.run("text.backspace", &json!({})).unwrap();
    assert_ne!(h.state().session.tab.doc.plain_text(), before);
}

/// Alt+Up moves the caret's line, in the window too (the caret's keys let it through).
#[test]
fn alt_up_moves_the_line() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("one\ntwo").unwrap());
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 1}, "focus": {"block": 1, "off": 1}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowUp);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "two\none");
}

/// `/` lists the commands that change the note, what follows narrows them, Enter removes what
/// was typed and runs the one chosen; one undo gives the command back, another the text. A
/// command with parameters asks for them.
#[test]
fn slash_commands_run_from_the_note() {
    let mut h = typing_in("word ");
    h.event(egui::Event::Text("/".into()));
    h.run();
    assert!(h.state().suggest.is_open());
    let ids: Vec<String> = h.state().suggest.items.iter().map(|i| i.link.clone()).collect();
    assert!(!ids.iter().any(|id| id.starts_with("text.") || id.starts_with("edit.")), "{ids:?}");
    h.event(egui::Event::Text("code bl".into()));
    h.run();
    assert_eq!(h.state().suggest.items.first().map(|i| i.link.as_str()), Some("format.codeBlock"));
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().suggest.is_open());
    let text = h.state().session.tab.doc.plain_text();
    assert!(text.contains("```") && !text.contains('/'), "{text:?}");
    h.state_mut().run("edit.undo", json!({}));
    h.state_mut().run("edit.undo", json!({}));
    assert_eq!(h.state().session.tab.doc.plain_text(), "word /code bl");

    let mut h = typing_in("");
    h.event(egui::Event::Text("/insert wikilink".into()));
    h.run();
    assert_eq!(h.state().suggest.items.first().map(|i| i.link.as_str()), Some("link.insertWikilink"));
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().suggest.is_open(), "Escape closes it");
    h.event(egui::Event::Text(" x".into()));
    h.run();
    assert!(!h.state().suggest.is_open(), "and it stays closed for this slash");
}

/// Not after a letter (a path, a date), not in code, not for a query that starts with a space.
#[test]
fn a_slash_lists_nothing_in_code_or_after_a_letter() {
    for (text, typed) in [("and", "/or"), ("```\ncode ", "/b"), ("", "/ b")] {
        let mut h = typing_in(text);
        h.event(egui::Event::Text(typed.into()));
        h.run();
        assert!(!h.state().suggest.is_open(), "{text:?} {typed:?}");
    }
}

/// Alt+click adds a cursor, typing goes to both, Escape keeps the main one, the last placed.
#[test]
fn alt_click_adds_a_cursor_and_escape_clears_them() {
    let mut h = typing_in("first\nsecond");
    let doc = h.state().session.tab.doc.clone();
    let p = h.state().editor.point_of(&doc, pyrite_engine::model::Pos::new(0, 5)).expect("the line is shown");
    h.hover_at(p);
    h.run();
    h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::ALT,
        });
    }
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    assert_eq!(h.state().session.tab.others.len(), 1, "{:?}", h.state().session.tab.sel);
    h.event(egui::Event::Text("!".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "first!\nsecond!");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().session.tab.others.is_empty());
    h.event(egui::Event::Text("?".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "first!?\nsecond!", "the last placed is the main one");
}

/// Shift+Up and Shift+Down extend every cursor's selection, a source line each; Up and Down
/// leave one cursor, the last placed, and move it (owner's bug of 2026-11-13; the last placed
/// since 2026-12-14); with the setting on, they move every cursor.
#[test]
fn up_and_down_leave_one_cursor_and_shift_extends_each() {
    let mut h = typing_in("ab\ncd\nef");
    h.state_mut().run("select.addCursorAbove", json!({}));
    h.run();
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    h.run();
    let s = &h.state().session.tab;
    assert!(s.others.len() == 1 && !s.sel.is_collapsed() && !s.others.iter().any(|c| c.is_collapsed()));
    let mut h = typing_in("ab\ncd\nef");
    h.state_mut().run("select.addCursorAbove", json!({}));
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    h.event(egui::Event::Text("!".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "ab!\ncd\nef");
    let mut h = typing_in("ab\ncd\nef");
    h.state_mut().run("editor.setMoveAllCursors", json!({"value": true}));
    h.state_mut().run("select.addCursorAbove", json!({}));
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    h.event(egui::Event::Text("!".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "ab!\ncd!\nef");
}

/// Dragging the selection with the mouse moves the text; a drag from outside it selects.
#[test]
fn the_selection_is_dragged_to_another_line() {
    let mut h = typing_in("word here\nthere");
    let select = json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 4}});
    h.state_mut().run("select.set", select);
    h.run();
    let at = |h: &Harness<'static, App>, block, off| {
        h.state().editor.point_of(&h.state().session.tab.doc, pyrite_engine::model::Pos::new(block, off)).unwrap()
    };
    let (from, to) = (at(&h, 0, 2), at(&h, 1, 5));
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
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
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), " here\ntherewore".replace("wore", "word"));
}

/// A session using a small dictionary of our own, on `text`, the caret at its end.
fn spelling(name: &str, text: &str) -> (std::path::PathBuf, Harness<'static, App>) {
    let dir = temp_root().join(format!("pyrite-ui-spell-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("xx.aff"), "SET UTF-8\nTRY abcdefghijklmnopqrstuvwxyz\n").unwrap();
    std::fs::write(dir.join("xx.dic"), "3\nbonjour\nmonde\nmaison\n").unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::from_text(text).unwrap());
    s.spell.folders = vec![dir.clone()];
    s.run("spell.toggleLanguage", &json!({"language": "xx"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    (dir, h)
}

/// Right click on a misspelled word: its suggestions, which replace it, one undo step; Add to
/// Dictionary makes it known. Elsewhere, the plain menu.
#[test]
fn a_misspelled_word_offers_corrections() {
    let (dir, mut h) = spelling("menu", "bonjuor monde\nautre\nfin");
    let doc = h.state().session.tab.doc.clone();
    let p = h.state().editor.point_of(&doc, pyrite_engine::model::Pos::new(0, 3)).expect("shown");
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
    // The suggestions come from another thread.
    for _ in 0..200 {
        h.step();
        if h.query_by_label("bonjour").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(h.query_by_label("Add to Dictionary").is_some());
    h.get_by_label("bonjour").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "bonjour monde\nautre\nfin");
    h.state_mut().run("edit.undo", json!({}));
    assert_eq!(h.state().session.tab.doc.plain_text(), "bonjuor monde\nautre\nfin");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The download goes through a dialog that says what it means; Cancel, which has the focus,
/// leaves nothing done. Agents must say they accept.
#[test]
fn downloading_a_dictionary_warns_first() {
    let (dir, mut h) = spelling("download", "mot");
    h.state_mut().run("spell.download", json!({}));
    h.run();
    assert!(h.state().download.is_some(), "it asks first");
    assert!(h.query_by_label("This goes out on the network").is_some());
    assert!(h.query_by_label("GitHub's privacy statement").is_some());
    assert!(h.state_mut().session.run("spell.download", &json!({"language": "fr"})).is_err(), "no consent, no network");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().download.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// In a narrow window the formatting bar wraps: every button stays inside the note's pane,
/// where a click reaches it.
#[test]
fn the_formatting_bar_stays_in_a_narrow_pane() {
    let mut h = harness(Session::new(pyrite_engine::model::Document::from_text("text").unwrap()));
    h.run();
    let panel_left = h.get_by_label("Show Backlinks").rect().min.x;
    let bar = h.get_by_label("Insert Diagram").rect();
    assert!(bar.max.x <= panel_left, "{bar:?} reaches past {panel_left}");
}

#[test]
fn tab_indents_the_list_item_and_keeps_the_keyboard_in_the_note() {
    let doc = pyrite_engine::model::Document::from_text("- one\n- item").unwrap();
    let mut s = Session::new(doc);
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 6}, "focus": {"block": 1, "off": 6}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "- one\n\t- item");
    // A focus moved to a widget by Tab would take the text instead of the note.
    h.input_mut().events.push(egui::Event::Text("s".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "- one\n\t- items");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "- one\n- items");
}

#[test]
fn tab_does_not_edit_in_reading_view() {
    let doc = pyrite_engine::model::Document::from_text("- item").unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "- item");
}

#[test]
fn typing_in_the_window_pairs_brackets() {
    let mut h = harness(Session::new(pyrite_engine::model::Document::new()));
    h.run();
    h.input_mut().events.push(egui::Event::Text("(".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "()");
}

#[test]
fn a_folded_list_item_hides_what_is_under_it() {
    let doc = pyrite_engine::model::Document::from_text("- a\n\t- b\n\t\t- c\n- d").unwrap();
    let mut s = Session::new(doc);
    s.run("format.toggleFold", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let shown: Vec<usize> = h.state().editor.lines.iter().map(|l| l.block).collect();
    assert_eq!(shown, vec![0, 3]);
}

/// The fold arrows in the margin (Obsidian's): none while the pointer is elsewhere; beside a
/// heading the pointer is over; always beside a folded one; a click folds and unfolds.
#[test]
fn the_margin_arrows_fold_and_unfold() {
    let doc = pyrite_engine::model::Document::from_text(
        "# Top
text
## Part
- a
	- b
end",
    )
    .unwrap();
    let mut h = harness(Session::new(doc));
    h.run();
    let arrows = |h: &Harness<'static, App>| h.query_all_by_label("Toggle Fold").count();
    h.event(egui::Event::PointerGone);
    h.run();
    assert_eq!(arrows(&h), 0, "the pointer is elsewhere");
    // Over the heading « Part » (block 2): its arrow shows, and a click folds it.
    let part = h.state().editor.lines.iter().find(|l| l.block == 2).map(|l| l.origin + egui::vec2(20.0, 5.0)).unwrap();
    h.event(egui::Event::PointerMoved(part));
    h.run();
    assert_eq!(arrows(&h), 1);
    h.get_by_label("Toggle Fold").click();
    h.run();
    assert!(h.state().session.tab.doc.block(2).unwrap().folded, "folded");
    let shown: Vec<usize> = h.state().editor.lines.iter().map(|l| l.block).collect();
    assert_eq!(shown, vec![0, 1, 2], "what was under it is hidden");
    // Folded, its arrow stays with the pointer gone; a click unfolds it.
    h.event(egui::Event::PointerGone);
    h.run();
    assert_eq!(arrows(&h), 1);
    h.get_by_label("Toggle Fold").click();
    h.run();
    assert!(!h.state().session.tab.doc.block(2).unwrap().folded, "unfolded");
}

#[test]
fn the_clipboard_html_goes_with_a_paste_but_not_a_plain_one() {
    let mut h = harness(Session::new(pyrite_engine::model::Document::new()));
    h.state_mut().clipboard_html = Some(|| Some("<b>x</b>".to_string()));
    h.run();
    h.event(egui::Event::Paste("x".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "**x**");
    h.state_mut().run("select.all", json!({}));
    h.event_modifiers(egui::Event::Paste("x".into()), Modifiers::COMMAND | Modifiers::SHIFT);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "x");
}

/// Owner's request (2026-12-02): a copy puts the selection on the clipboard as its Markdown and
/// as HTML (a webmail pastes it formatted); pasted back into Pyrite, its Markdown comes back.
#[test]
fn a_copy_carries_html_and_pyrite_pastes_its_markdown() {
    thread_local! {
        static COPIED: std::cell::RefCell<Option<(String, String)>> = const { std::cell::RefCell::new(None) };
    }
    let doc = pyrite_engine::model::Document::from_text("Un **gras** et [[Note|lien]]").unwrap();
    let mut h = harness(Session::new(doc));
    h.state_mut().copy_html = Some(|text, html| {
        COPIED.with(|c| *c.borrow_mut() = Some((text.to_string(), html.to_string())));
        true
    });
    h.state_mut().clipboard_html = Some(|| COPIED.with(|c| c.borrow().as_ref().map(|(_, html)| html.clone())));
    h.run();
    h.state_mut().run("select.all", json!({}));
    h.event(egui::Event::Copy);
    h.run();
    h.run();
    let (text, html) = COPIED.with(|c| c.borrow().clone()).expect("copied with its HTML");
    assert_eq!(text, "Un **gras** et [[Note|lien]]");
    assert!(html.contains("Un <strong>gras</strong> et lien"), "{html}");
    // Pasted into Pyrite: the Markdown, not the HTML read back.
    h.state_mut().run("caret.docEnd", json!({}));
    h.event(egui::Event::Paste(text));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "Un **gras** et [[Note|lien]]Un **gras** et [[Note|lien]]");
}

/// The editor's menu, its submenus: Insert lists what goes in; Paragraph › Heading 2 makes
/// the line a heading.
#[test]
fn the_editors_menu_formats_from_its_submenus() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("Words").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let line = h.state().editor.lines.iter().find(|l| l.block == 0).map(|l| l.screen_rect()).expect("line");
    let p = egui::pos2(line.left() + 12.0, line.center().y);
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
    h.run();
    h.get_by_label("Insert").hover();
    h.run();
    assert!(h.query_by_label("Code block").is_some() && h.query_by_label("Diagram").is_some());
    h.get_by_label("Paragraph").hover();
    h.run();
    h.get_all_by_label("Heading 2").last().expect("the menu row").click();
    h.run();
    h.run();
    assert_eq!(h.state().session.tab.doc.block(0).unwrap().text, "## Words");
}

/// The context menu opened from the keyboard reaches its submenus as the right click's does
/// (in a plain area, going to a submenu's row closed it): Paragraph › Heading 2.
#[test]
fn the_keyboards_context_menu_reaches_its_submenus() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("Words").unwrap());
    s.run("caret.docStart", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("editor.contextMenu", json!({}));
    h.run();
    h.run();
    h.get_by_label("Paragraph").hover();
    h.run();
    h.get_all_by_label("Heading 2").last().expect("the submenu's row").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.block(0).unwrap().text, "## Words");
    assert!(!h.state().editor.caret_menu.is_open(), "closed once chosen");
}

/// Down from a row's start goes down a row each time, the caret shown at the start of the row
/// it reaches (owner's bug, 2026-11-13 « line ends »: in a long paragraph the caret went
/// to the end of the row above, the same place in the text, and Down then stayed there).
#[test]
fn down_from_a_rows_start_goes_down_every_row() {
    let para = "Une phrase assez longue pour que le paragraphe passe à la ligne plusieurs fois. ".repeat(12);
    let mut s = Session::new(pyrite_engine::model::Document::from_text(&format!("{para}\n\nfin")).unwrap());
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    let shown = |h: &Harness<'static, App>| {
        let st = h.state();
        st.editor.caret_on_screen(&st.session.tab.doc, st.session.tab.sel.focus).expect("the caret")
    };
    let rows = h.state().editor.line_frame(0).map(|r| r.height()).expect("the paragraph") / shown(&h).height();
    assert!(rows > 9.0, "the paragraph wraps: {rows} rows");
    let mut last = shown(&h);
    // Rows in view, the view not scrolled.
    for k in 1..=8 {
        h.key_press(Key::ArrowDown);
        h.run();
        let now = shown(&h);
        assert!(now.top() > last.top() + 1.0, "Down {k}: the caret stays at {now:?}, from {last:?}");
        assert!((now.left() - last.left()).abs() < 1.0, "Down {k}: at the row's start, {now:?} under {last:?}");
        last = now;
    }
}

/// End from before a bold run that opens a long paragraph goes to the end of the row as it
/// shows once the caret has left the run (owner's bug, 2026-12-14: Live Preview showed the
/// `**` around the caret, End found the row's end with them, and the row, laid out again
/// without them, went on past the caret).
#[test]
fn end_goes_to_the_end_of_the_row_as_shown() {
    let para = format!("**État :** {}", "une phrase assez longue pour passer à la ligne plusieurs fois. ".repeat(8));
    let mut s = Session::new(pyrite_engine::model::Document::from_text(&format!("{para}\n\nfin")).unwrap());
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press(Key::End);
    h.run();
    let st = h.state();
    let (doc, focus) = (&st.session.tab.doc, st.session.tab.sel.focus);
    let row = st.editor.caret_row(doc, focus).expect("the caret's row");
    let text = doc.block(0).map(|b| b.text.clone()).unwrap_or_default();
    // The caret ends the first row as shown, before the space it breaks after.
    let first = st.editor.caret_row(doc, pyrite_engine::model::Pos::new(0, 0)).expect("the first row");
    assert_eq!(focus.off + 1, first.end, "End at {:?}, the first row {first:?} ({row:?})", text.get(..focus.off));
    assert!(focus.off > 20, "{}", focus.off);
}
