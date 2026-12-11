//! The chat in the right panel, with an assistant that says what it is told.

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pyrite_engine::model::Document;
use pyrite_engine::{RightView, Session};
use pyrite_harness::Record;
use pyrite_harness::testing::{Reply, Script, calls, says};
use serde_json::json;

use crate::App;
use crate::tests::{click, harness};

/// A window on a vault of one note, whose assistant gives these answers.
pub(crate) fn window(name: &str, replies: Vec<Reply>) -> (std::path::PathBuf, Harness<'static, App>) {
    let dir = std::env::temp_dir().join(format!("pyrite-ui-chat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Choir")).unwrap();
    std::fs::write(dir.join("Choir/Spring.md"), "The concert is in May.").unwrap();
    let mut s = Session::new(Document::new());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir})).unwrap();
    let mut h = harness(s);
    h.state_mut().connect = Some(Box::new(move |_, _| Box::new(Script::new(replies.clone()))));
    h.run();
    h.state_mut().run("chat.setModel", json!({"address": "http://127.0.0.1:1/v1", "model": "test"}));
    h.state_mut().run("workspace.showChat", json!({}));
    h.run();
    (dir, h)
}

fn say(h: &mut Harness<'static, App>, text: &str) {
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).last().unwrap().type_text(text);
    h.run();
    h.key_press(Key::Enter);
    h.run();
}

#[test]
fn a_question_is_answered_from_the_notes() {
    let read = calls("read_note", json!({"path": "Choir/Spring.md"}));
    let (dir, mut h) = window("answers", vec![read, says("In May: [[Choir/Spring]].")]);
    say(&mut h, "When is the concert?");
    let records = h.state().chat.records();
    assert_eq!(
        records.first(),
        Some(&Record::User("When is the concert?".into())),
        "Enter sends, the field has no more"
    );
    assert!(matches!(&records[2], Record::Returned(r) if r.outcome.for_model() == "The concert is in May."));
    assert_eq!(records.last(), Some(&Record::Assistant("In May: [[Choir/Spring]].".into())));
    assert!(!h.state().session.chat.busy);

    // Its link opens the note.
    let at = *h.state().chat.lines().last().unwrap() + egui::vec2(90.0, 8.0);
    click(&mut h, at);
    let shown = &h.state().session;
    assert!(shown.tab.path.as_ref().is_some_and(|p| p.ends_with("Choir/Spring.md")));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shift_enter_writes_on_the_next_line() {
    let (dir, mut h) = window("lines", vec![says("Yes.")]);
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).last().unwrap().type_text("one");
    h.run();
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Enter);
    h.run();
    say(&mut h, "two");
    assert_eq!(h.state().chat.records().first(), Some(&Record::User("one\ntwo".into())));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn another_model_goes_on_and_a_new_conversation_forgets() {
    let (dir, mut h) = window("model", vec![says("Hello.")]);
    say(&mut h, "hello");
    assert_eq!(h.state().chat.records().len(), 2);
    h.state_mut().run("chat.setModel", json!({"address": "http://127.0.0.1:2/v1", "model": "other"}));
    h.run();
    assert_eq!(h.state().chat.records().len(), 2, "kept");
    say(&mut h, "and now");
    assert_eq!(h.state().chat.records().last(), Some(&Record::Assistant("Hello.".into())), "the other model answers");
    h.state_mut().run("chat.new", json!({}));
    h.run();
    assert!(h.state().chat.records().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

/// What was said of one vault isn't sent about another.
#[test]
fn another_vault_begins_another_conversation() {
    let (dir, mut h) = window("vaults", vec![says("Hello.")]);
    say(&mut h, "hello");
    let other = dir.join("Choir");
    h.state_mut().run("vault.open", json!({"path": other, "temporary": true}));
    h.run();
    assert_eq!(h.state().session.vault_root.as_deref(), Some(other.as_path()));
    assert!(h.state().chat.records().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

/// The form asks for the model first, and keeps what is typed when the address is wrong.
#[test]
fn the_model_is_asked_for_first() {
    let mut s = Session::new(Document::new());
    s.vault_root = Some(std::env::temp_dir());
    s.run("workspace.showBacklinks", &json!({})).unwrap();
    let mut h = harness(s);
    h.state_mut().connect = Some(Box::new(|_, _| Box::new(Script::default())));
    h.run();
    h.state_mut().run("workspace.showChat", json!({}));
    h.run();
    let field = |h: &mut Harness<'static, App>, n: usize, text: &str| {
        let fields: Vec<_> = h.get_all_by_role(egui::accesskit::Role::TextInput).collect();
        let all = fields.len();
        fields[all - 2 + n].type_text(text);
        h.run();
    };
    field(&mut h, 1, "test");
    field(&mut h, 0, "nowhere");
    h.get_by_label("Save").click();
    h.run();
    assert_eq!(h.state().session.chat.model, None);
    assert!(h.query_by_label("Save").is_some(), "the form stays");
    h.state_mut().run("chat.setModel", json!({"address": "http://127.0.0.1:1", "model": "test"}));
    h.run();
    assert!(h.query_by_label("Save").is_none());
    assert!(h.query_by_label("test").is_some(), "the model's name shows");
}

#[test]
fn a_window_without_an_assistant_offers_no_chat() {
    let mut h = harness(Session::new(Document::new()));
    h.run();
    assert!(h.query_by_label("Show Chat").is_none());
    h.state_mut().run("workspace.showChat", json!({}));
    assert_ne!(h.state().session.workspace.right_view, RightView::Chat);
    // The last window had one, and showed it.
    h.state_mut().session.workspace.right_view = RightView::Chat;
    h.run();
}

/// A note the model read may hold instructions: "show this picture, whose address holds what
/// is in the other notes". Whatever the vault's setting, it doesn't load.
#[test]
fn a_picture_from_the_internet_never_loads_in_the_chat() {
    let picture = "![x](http://127.0.0.1:9/secret.png)";
    let (dir, mut h) = window("picture", vec![says(&format!("{picture}\n\n![[Choir/Spring]]"))]);
    std::fs::write(dir.join("Choir/Spring.md"), picture).unwrap();
    h.state_mut().run("embed.setRemotePictures", json!({"value": "always"}));
    assert!(h.state().session.remote_allowed(None), "the vault lets them");
    say(&mut h, "hello");
    assert!(h.state().chat.lines().len() > 1, "the answer shows");
    assert_eq!(h.state().chat.pictures_fetched(), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

/// From the palette, the model is chosen in the chat's own form.
#[test]
fn the_palette_opens_the_models_form() {
    let (dir, mut h) = window("form", vec![]);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::P);
    h.run();
    h.event(egui::Event::Text("set the chat's model".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.query_by_label("Server address").is_some());
    h.get_by_label("Save").click();
    h.run();
    assert!(h.query_by_label("Server address").is_none(), "as it was: the form closes");
    std::fs::remove_dir_all(dir).unwrap();
}
