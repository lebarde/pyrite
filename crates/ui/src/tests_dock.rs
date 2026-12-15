//! The palette and the chat as one place at the right of the window ([`crate::dock`]).

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pyrite_engine::model::Document;
use pyrite_engine::{RightView, Session};
use pyrite_harness::Record;
use pyrite_harness::testing::says;
use serde_json::json;

use crate::App;
use crate::tests::{click, harness};
use crate::tests_chat::window;

fn open_commands(h: &mut Harness<'static, App>) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
}

/// Type in the field that has the keyboard.
fn type_text(h: &mut Harness<'static, App>, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.run();
}

fn press(h: &mut Harness<'static, App>, key: Key) {
    h.key_press(key);
    h.run();
}

/// Where the note shows.
fn note(h: &Harness<'static, App>) -> egui::Rect {
    h.state().editor.view_rect.expect("the note shows")
}

/// A window on the chat, a note open beside it.
fn chat_beside_a_note(name: &str) -> (std::path::PathBuf, Harness<'static, App>) {
    let (dir, mut h) = window(name, vec![says("Hello.")]);
    h.state_mut().run("file.open", json!({"path": "Choir/Spring.md"}));
    h.state_mut().run("workspace.showChat", json!({}));
    h.run();
    (dir, h)
}

#[test]
fn the_commands_pass_over_the_note_at_its_right() {
    let mut h = harness(Session::new(Document::from_text("Some text.").unwrap()));
    h.run();
    let before = note(&h);
    let view = h.state().session.workspace;
    open_commands(&mut h);
    assert_eq!(note(&h), before, "the note doesn't move");
    let field = h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().rect();
    assert!(field.left() > 450.0 && field.right() > 850.0, "at the right: {field:?}");
    press(&mut h, Key::Escape);
    assert!(h.state().palette.is_none());
    assert_eq!(h.state().session.workspace, view, "the panels as they were");
    assert_eq!(note(&h), before);
}

#[test]
fn tab_goes_from_one_to_the_other_with_the_text() {
    let (dir, mut h) = window("tab", vec![]);
    press(&mut h, Key::Escape);
    open_commands(&mut h);
    type_text(&mut h, "when is it");
    press(&mut h, Key::Tab);
    assert!(h.state().palette.is_none());
    assert_eq!(h.state().chat.draft(), "when is it");
    type_text(&mut h, "?");
    assert_eq!(h.state().chat.draft(), "when is it?", "the field has the keyboard");
    press(&mut h, Key::Tab);
    assert_eq!(h.state().palette.as_ref().map(|p| p.query.as_str()), Some("when is it?"));
    assert_eq!(h.state().chat.draft(), "");
    type_text(&mut h, "!");
    assert_eq!(h.state().palette.as_ref().map(|p| p.query.as_str()), Some("when is it?!"), "after what was typed");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Several lines don't fit in the commands' field: they stay in the chat's.
#[test]
fn several_lines_stay_in_the_chat() {
    let (dir, mut h) = window("several", vec![]);
    type_text(&mut h, "one");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    h.run();
    press(&mut h, Key::Tab);
    assert_eq!(h.state().palette.as_ref().map(|p| p.query.as_str()), Some(""));
    assert_eq!(h.state().chat.draft(), "one\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_no_command_matches_is_asked_to_the_assistant() {
    let (dir, mut h) = window("bridge", vec![says("In May.")]);
    press(&mut h, Key::Escape);
    open_commands(&mut h);
    type_text(&mut h, "when is the spring concert?");
    press(&mut h, Key::Enter);
    assert!(h.state().palette.is_none());
    let records = h.state().chat.records();
    assert_eq!(records.first(), Some(&Record::User("when is the spring concert?".into())));
    assert_eq!(records.get(1), Some(&Record::Assistant("In May.".into())));
    assert_eq!(h.state().session.workspace.right_view, RightView::Chat);
    std::fs::remove_dir_all(dir).unwrap();
}

/// What a command matches is never sent to a model by Enter.
#[test]
fn a_command_comes_before_the_assistant() {
    let (dir, mut h) = window("first", vec![says("Hello.")]);
    press(&mut h, Key::Escape);
    open_commands(&mut h);
    type_text(&mut h, "toggle left sidebar");
    let shown = h.state().session.workspace.left_sidebar;
    press(&mut h, Key::Enter);
    assert_ne!(h.state().session.workspace.left_sidebar, shown, "the command ran");
    assert!(h.state().chat.records().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Without a model, the question waits in the chat's field while one is chosen.
#[test]
fn a_question_waits_for_a_model() {
    let mut s = Session::new(Document::new());
    s.vault_root = Some(crate::tests::temp_root());
    let mut h = harness(s);
    h.state_mut().connect = Some(Box::new(|_, _| Box::new(pyrite_harness::testing::Script::default())));
    h.run();
    open_commands(&mut h);
    type_text(&mut h, "when is the spring concert?");
    press(&mut h, Key::Enter);
    assert_eq!(h.state().session.workspace.right_view, RightView::Chat);
    assert_eq!(h.state().chat.draft(), "when is the spring concert?");
    assert!(h.query_by_label("Add a Connector").is_some(), "one is asked for");
}

#[test]
fn the_chat_is_wide_until_escape() {
    let (dir, mut h) = chat_beside_a_note("wide");
    let wide = note(&h).right();
    type_text(&mut h, "hello");
    press(&mut h, Key::Enter);
    // What was asked, the answer, what it cost.
    assert_eq!(h.state().chat.records().len(), 3);
    press(&mut h, Key::Escape);
    let usual = note(&h).right();
    assert!(usual > wide + 50.0, "the note has its room back: {wide} → {usual}");
    let s = &h.state().session;
    assert!(s.workspace.right_sidebar && s.workspace.right_view == RightView::Chat, "the conversation stays");
    type_text(&mut h, "Now: ");
    let text = h.state().session.tab.doc.plain_text();
    assert!(text.contains("Now: "), "the keyboard is the note's again: {text}");
    h.state_mut().run("workspace.showChat", json!({}));
    h.run();
    assert!((note(&h).right() - wide).abs() < 1.0, "wide again");
    h.state_mut().run("workspace.showOutline", json!({}));
    h.run();
    assert!((note(&h).right() - usual).abs() < 1.0, "another view has the usual width");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A command run from the chat's place closes it up, as Escape does.
#[test]
fn a_command_run_gives_the_note_its_room_back() {
    let (dir, mut h) = chat_beside_a_note("run");
    let wide = note(&h).right();
    press(&mut h, Key::Tab);
    type_text(&mut h, "toggle left sidebar");
    press(&mut h, Key::Enter);
    assert!(note(&h).right() > wide + 50.0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_name_clicked_goes_there() {
    let (dir, mut h) = window("names", vec![]);
    press(&mut h, Key::Escape);
    open_commands(&mut h);
    // (The panel's own, under the commands, is the first.)
    let chat = h.get_all_by_label("Chat").last().unwrap().rect().center();
    click(&mut h, chat);
    h.run();
    assert!(h.state().palette.is_none());
    let commands = h.get_by_label("Commands").rect().center();
    click(&mut h, commands);
    h.run();
    assert!(h.state().palette.as_ref().is_some_and(|p| p.docked));
    std::fs::remove_dir_all(dir).unwrap();
}

/// The panel's buttons stay in reach over the commands (owner's request).
#[test]
fn the_panels_buttons_work_over_the_commands() {
    let (dir, mut h) = window("buttons", vec![]);
    press(&mut h, Key::Escape);
    let buttons = ["Show Backlinks", "Show Outline", "Show Chat"];
    for view in [RightView::Outline, RightView::Backlinks] {
        open_commands(&mut h);
        for label in buttons {
            assert!(h.query_all_by_label(label).count() > 0, "{label}");
        }
        let label = if view == RightView::Outline { "Show Outline" } else { "Show Backlinks" };
        let place = h.get_all_by_label(label).last().unwrap().rect().center();
        let field = h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().rect();
        assert!(place.x > field.left() && place.y < field.top(), "over the field");
        h.get_all_by_label(label).last().unwrap().click();
        h.run_steps(4);
        assert!(h.state().palette.is_none());
        let w = h.state().session.workspace;
        assert!(w.right_sidebar && w.right_view == view, "{w:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Without an assistant, the palette is the palette.
#[test]
fn without_an_assistant_there_are_only_the_commands() {
    let mut h = harness(Session::new(Document::new()));
    h.run();
    open_commands(&mut h);
    assert!(h.query_by_label("Chat").is_none());
    type_text(&mut h, "no command has this name");
    assert!(h.query_by_label("Ask the assistant").is_none());
    press(&mut h, Key::Tab);
    assert!(h.state().palette.is_some());
}

/// The Quick Switcher, and a list opened from elsewhere, stay in the middle of the window.
#[test]
fn the_quick_switcher_stays_in_the_middle() {
    let (dir, mut h) = window("switcher", vec![]);
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    h.run();
    assert!(h.state().palette.as_ref().is_some_and(|p| p.notes && !p.docked));
    press(&mut h, Key::Escape);
    h.state_mut().ask_params("format.heading", "{}");
    h.run();
    assert!(h.state().palette.as_ref().is_some_and(|p| !p.docked));
    press(&mut h, Key::Escape);
    press(&mut h, Key::Escape);
    // Reached from the commands, a list stays in their place.
    open_commands(&mut h);
    type_text(&mut h, "quick switcher");
    press(&mut h, Key::Enter);
    assert!(h.state().palette.as_ref().is_some_and(|p| p.notes && !p.docked), "as from its key");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Focus Mode shows the note alone: the chat, asked for, ends it.
#[test]
fn the_chat_ends_focus_mode() {
    let (dir, mut h) = window("focus", vec![]);
    press(&mut h, Key::Escape);
    h.state_mut().run("workspace.toggleFocusMode", json!({"value": true}));
    h.run();
    open_commands(&mut h);
    press(&mut h, Key::Tab);
    assert!(!h.state().session.focus_mode());
    assert_eq!(h.state().session.workspace.right_view, RightView::Chat);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The commands' field is at the bottom, as the chat's (owner's request, 2026-12-12): the rows
/// go up from it, Up going on to the next; in the chat, `/` brings the commands back.
#[test]
fn the_field_is_at_the_bottom_for_both_and_a_slash_goes_to_the_commands() {
    let (dir, mut h) = chat_beside_a_note("bottom");
    let chat = h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).last().unwrap().rect();
    open_commands(&mut h);
    let field = h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().rect();
    let window = h.ctx.content_rect();
    assert!(field.bottom() > window.height() * 0.8, "at the bottom: {field:?} in {window:?}");
    assert!((field.top() - chat.top()).abs() < 80.0, "where the chat's is: {field:?}, {chat:?}");
    press(&mut h, Key::ArrowUp);
    assert_eq!(h.state().palette.as_ref().map(|p| p.selected), Some(1), "up, to the next row");

    press(&mut h, Key::Tab);
    assert!(h.state().palette.is_none());
    type_text(&mut h, "/");
    h.run();
    let pal = h.state().palette.as_ref().expect("the commands");
    assert!(pal.query.is_empty() && h.state().chat.draft().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

/// On a phone the chat is the right drawer and the commands are at the bottom, over the
/// keyboard: going from one to the other closes the drawer, which hid them.
#[test]
fn on_a_phone_the_commands_close_the_chats_drawer() {
    let (dir, mut h) = window("phone", vec![says("Hello.")]);
    h.set_size(egui::vec2(400.0, 800.0));
    h.run();
    h.state_mut().run("workspace.showChat", json!({}));
    h.run();
    assert!(h.state().session.workspace.right_sidebar);
    h.get_by_label("Commands").click();
    h.run();
    assert!(h.state().palette.is_some(), "the commands");
    assert!(!h.state().session.workspace.right_sidebar, "the drawer closed");
    std::fs::remove_dir_all(dir).unwrap();
}
