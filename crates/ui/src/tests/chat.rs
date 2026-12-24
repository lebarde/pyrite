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
use crate::tests::{click, frame, fresh_dir, harness};

/// A window on a vault of one note, whose assistant gives these answers.
pub(super) fn window(name: &str, replies: Vec<Reply>) -> (std::path::PathBuf, Harness<'static, App>) {
    let dir = fresh_dir(&format!("chat-{name}"));
    let h = window_on(&dir, replies);
    (dir, h)
}

/// The same, the vault in the folder `dir`.
pub(super) fn window_on(dir: &std::path::Path, replies: Vec<Reply>) -> Harness<'static, App> {
    std::fs::create_dir_all(dir.join("Choir")).unwrap();
    if !dir.join("Choir/Spring.md").exists() {
        std::fs::write(dir.join("Choir/Spring.md"), "The concert is in May.").unwrap();
    }
    let mut s = Session::new(Document::new());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir})).unwrap();
    let mut h = harness(s);
    h.state_mut().connect = Some(Box::new(move |_, _| Box::new(Script::new(replies.clone()))));
    h.run();
    connect(&mut h, "Home", &["test"]);
    h.state_mut().run("workspace.showChat", json!({}));
    h.run();
    h
}

/// Add a connector with these models.
fn connect(h: &mut Harness<'static, App>, connector: &str, models: &[&str]) {
    h.state_mut().run("chat.setConnector", json!({"name": connector, "address": "http://127.0.0.1:1/v1"}));
    for model in models {
        h.state_mut().run("chat.addModel", json!({"model": format!("{connector}/{model}")}));
    }
    h.run();
}

fn labelled(h: &mut Harness<'static, App>, label: &str) {
    let at = h.get_all_by_label(label).last().unwrap_or_else(|| panic!("{label}")).rect().center();
    h.hover_at(at);
    settle(h);
    for pressed in [true, false] {
        let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
        h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers });
    }
    settle(h);
}

/// A few frames. (A field's caret that blinks asks for more without end.)
fn settle(h: &mut Harness<'static, App>) {
    h.run_steps(4);
}

/// The rows of models on the screen: each one's name, whether it is the current one, whether it
/// is the default one.
fn rows(h: &Harness<'static, App>) -> Vec<(String, bool, bool)> {
    let chat = &h.state().session.chat;
    let toggled = |label: &str| {
        let node = h.query_all_by_label(label).last()?;
        Some(egui_kittest::kittest::NodeT::accesskit_node(&node).toggled() == Some(egui::accesskit::Toggled::True))
    };
    let row = |m: pyrite_engine::chat::ModelRow| {
        let default = toggled(&crate::models::tick_name(&m.model))?;
        // (The button that opens the menu holds the name too.)
        Some((m.model, toggled(&m.name)?, default))
    };
    chat.models().into_iter().filter_map(row).collect()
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
    assert!(matches!(&records[2], Record::Returned(r) if r.outcome.for_model() == "1: The concert is in May.\n"));
    assert_eq!(records.get(3), Some(&Record::Assistant("In May: [[Choir/Spring]].".into())));
    assert!(matches!(records.last(), Some(Record::Spent(_))), "then what it cost");
    assert!(!h.state().session.chat.busy);

    // Its link opens the note.
    let lines = h.state().chat.lines();
    let at = lines[lines.len() - 2] + egui::vec2(90.0, 8.0);
    click(&mut h, at);
    let shown = &h.state().session;
    assert!(shown.tab.path.as_ref().is_some_and(|p| p.ends_with("Choir/Spring.md")));
    std::fs::remove_dir_all(dir).unwrap();
}

/// The model's steps fold into a line that sums them up: a click on it shows each step on its
/// line, a click on one what it holds. The note open beside isn't touched.
#[test]
fn a_click_shows_what_the_model_thought_and_what_its_tools_gave() {
    let read = calls("read_note", json!({"path": "Choir/Spring.md"})).after_thinking("Look in the notes.");
    let (dir, mut h) = window("thoughts", vec![read, says("In May.")]);
    say(&mut h, "When is the concert?");
    assert!(matches!(&h.state().chat.records()[1], Record::Thought(t) if t == "Look in the notes."));
    // What was asked, the steps, the answer, what it cost.
    assert_eq!(h.state().chat.lines().len(), 4, "folded");
    assert!(h.query_by_label("Thought, read Spring").is_some(), "the steps, summed up");
    let before = h.state().session.tab.doc.blocks.clone();

    let line = |h: &Harness<'static, App>, n: usize| h.state().chat.lines()[n] + egui::vec2(40.0, 8.0);
    let steps = line(&h, 1);
    click(&mut h, steps);
    settle(&mut h);
    assert_eq!(h.state().chat.lines().len(), 6, "each step on its line");
    // Under the call, the note it read.
    let at = line(&h, 3);
    click(&mut h, at);
    settle(&mut h);
    assert_eq!(h.state().chat.lines().len(), 7, "the call shows whole");
    assert_eq!(line(&h, 3), at, "where it was clicked");
    click(&mut h, at);
    settle(&mut h);
    assert_eq!(h.state().chat.lines().len(), 6, "and folds again");
    let at = line(&h, 2);
    click(&mut h, at);
    settle(&mut h);
    assert_eq!(h.state().chat.lines().len(), 7, "what it thought");
    click(&mut h, steps);
    settle(&mut h);
    assert_eq!(h.state().chat.lines().len(), 4, "all of it folds again");
    assert_eq!(h.state().session.tab.doc.blocks, before);
    std::fs::remove_dir_all(dir).unwrap();
}

/// An engine that never answers: the model works for ever.
struct Works;

impl pyrite_harness::Agent for Works {
    fn start(&mut self, _: pyrite_harness::Turn<'_>) {}
    fn poll(&mut self) -> Option<pyrite_harness::Event> {
        None
    }
    fn result(&mut self, _: &pyrite_harness::Returned) {}
    fn stop(&mut self) {}
}

/// While the model works, where its words will come, an icon moves as the theme says (the
/// built-in one turns a star), and says it thinks; the window keeps drawing until it is done.
#[test]
fn the_model_at_work_shows_where_it_will_speak() {
    use crate::tests::transition::{at_rest, frame_at, lines_in};
    let (dir, mut h) = window("works", Vec::new());
    h.state_mut().connect = Some(Box::new(|_, _| Box::new(Works)));
    // Another model: a conversation with the engine that works.
    connect(&mut h, "Slow", &["slow"]);
    h.state_mut().run("chat.setModel", json!({"model": "Slow/slow"}));
    h.run();
    // A few frames each: the window won't rest while the model works.
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).last().unwrap().type_text("When?");
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(h.state().session.chat.busy);
    frame_at(&mut h, 100.0);
    let at = h.state().chat.waiting().expect("drawn");
    let asked = *h.state().chat.lines().first().unwrap();
    assert!(at.top() > asked.y, "under what was asked");
    let icon = egui::Rect::from_min_size(at.left_top(), egui::vec2(at.height(), at.height()));
    let still = lines_in(&h, icon);
    frame_at(&mut h, 100.6);
    let turned = lines_in(&h, icon);
    assert!(!still.is_empty() && still != turned, "it moves: {still:?}");
    assert!(!at_rest(&h), "the window keeps drawing");

    h.state_mut().run("chat.stop", json!({}));
    h.run_steps(3);
    assert_eq!(h.state().chat.waiting(), None, "gone with the turn");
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
    // What was asked, the answer, what it cost.
    assert_eq!(h.state().chat.records().len(), 3);
    connect(&mut h, "Cloud", &["other"]);
    h.state_mut().run("chat.setModel", json!({"model": "Cloud/other"}));
    h.run();
    assert_eq!(h.state().chat.records().len(), 3, "kept");
    say(&mut h, "and now");
    let answers = h.state().chat.records().iter().filter(|r| matches!(r, Record::Assistant(_))).count();
    assert_eq!(answers, 2, "the other model answers");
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

/// From nothing to a model: the chat leads to the settings, whose form adds a connector, then
/// one of the models its server has.
#[test]
fn the_first_model_is_set_in_the_settings() {
    let mut s = Session::new(Document::new());
    s.vault_root = Some(crate::tests::temp_root());
    let mut h = harness(s);
    h.state_mut().connect = Some(Box::new(|_, _| Box::new(Script::default())));
    h.state_mut().offered = Some(Box::new(|server, _| {
        assert_eq!(server.key.as_ref().map(pyrite_engine::chat::Key::reveal), Some("sk-1"));
        let (say, heard) = std::sync::mpsc::channel();
        say.send(Ok(vec!["big".into(), "small".into()])).unwrap();
        heard
    }));
    settle(&mut h);
    h.state_mut().run("workspace.showChat", json!({}));
    settle(&mut h);
    labelled(&mut h, "Add a Connector");
    assert!(h.state().settings.is_some());
    let write = |h: &mut Harness<'static, App>, field: &str, text: &str| {
        labelled(h, field);
        h.event(egui::Event::Text(text.into()));
        settle(h);
    };
    write(&mut h, "Server address", "nowhere");
    h.get_by_label("Save").click();
    settle(&mut h);
    assert!(h.state().session.chat.connectors().is_empty());
    assert!(h.query_all_by_label("Server address").count() > 0, "the form stays");
    // A server people use fills it.
    labelled(&mut h, "Ollama");
    write(&mut h, "API key", "sk-1");
    h.get_by_label("Save").click();
    settle(&mut h);
    let connectors = h.state().session.chat.connectors();
    assert_eq!((connectors[0].name.as_str(), connectors[0].key), ("Ollama", true));
    assert!(h.query_all_by_label("Server address").count() == 0, "the form closes");
    // Its models are offered at once; Enter takes the one found.
    h.event(egui::Event::Text("SMA".into()));
    settle(&mut h);
    assert!(h.query_by_label("small").is_some() && h.query_by_label("big").is_none());
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().session.chat.model().map(|m| m.name).as_deref(), Some("small"));
    // The next one: one the server doesn't name can be typed.
    h.event(egui::Event::Text("other".into()));
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().session.chat.models()[1].model, "Ollama/other");
}

/// The owner's rule: the chat's menu is a shortcut to the settings. Whatever is set, both offer
/// the same models, with the same one in use and the same default one, and the same ways to add.
#[test]
fn the_settings_and_the_chats_menu_offer_the_same() {
    let (dir, mut h) = window("same", vec![]);
    connect(&mut h, "Cloud", &["big", "a/b"]);
    let expected = |h: &Harness<'static, App>| -> Vec<_> {
        h.state().session.chat.models().into_iter().map(|m| (m.model, m.current, m.default)).collect()
    };
    let steps = [
        ("chat.setModel", json!({"model": "Cloud/big"})),
        ("chat.setDefaultModel", json!({"model": "Home/test"})),
        ("chat.new", json!({})),
        ("chat.removeModel", json!({"model": "Cloud/big"})),
        ("chat.setDefaultModel", json!({"model": ""})),
        ("chat.addModel", json!({"model": "Home/new"})),
    ];
    for (id, params) in steps {
        h.state_mut().run(id, params);
        h.state_mut().run("workspace.showChat", json!({}));
        settle(&mut h);
        let current = h.state().session.chat.models().into_iter().find(|m| m.current);
        labelled(&mut h, current.as_ref().map_or("Choose a model", |m| &m.name));
        let menu = rows(&h);
        let ways =
            |h: &Harness<'static, App>| ["Add an AI Model", "Add a Connector"].map(|l| h.query_by_label(l).is_some());
        assert_eq!(ways(&h), [true, true], "{id}");
        h.key_press(Key::Escape);
        settle(&mut h);
        assert!(rows(&h).is_empty(), "{id}: the menu closes");
        // Its two ways lead to the settings, which have the same rows.
        for way in ["chat.addModel", "chat.setConnector"] {
            h.state_mut().run(way, json!({}));
            settle(&mut h);
            assert!(h.state().settings.is_some(), "{way}");
            assert_eq!(rows(&h), menu, "{id}, {way}");
            h.key_press(Key::Escape);
            settle(&mut h);
        }
        assert_eq!(menu, expected(&h), "{id}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_menu_changes_the_model_and_the_default_one() {
    let (dir, mut h) = window("menu", vec![]);
    connect(&mut h, "Cloud", &["big"]);
    let state = |h: &Harness<'static, App>| {
        let models = h.state().session.chat.models();
        let of = |f: fn(&pyrite_engine::chat::ModelRow) -> bool| models.iter().find(|m| f(m)).map(|m| m.name.clone());
        (of(|m| m.current), of(|m| m.default))
    };
    assert_eq!(state(&h), (None, None));
    // Enter asks which model first; the message waits.
    h.event(egui::Event::Text("hello".into()));
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().chat.draft(), "hello");
    labelled(&mut h, "big");
    assert_eq!(state(&h), (Some("big".into()), None));
    assert!(rows(&h).is_empty(), "the menu closes");
    h.event(egui::Event::Text("!".into()));
    settle(&mut h);
    assert_eq!(h.state().chat.draft(), "hello!", "and one goes on writing");
    labelled(&mut h, "big");
    labelled(&mut h, "Default: Home/test");
    assert_eq!(state(&h), (Some("big".into()), Some("test".into())));
    assert_eq!(rows(&h).len(), 2, "a tick leaves the menu open");
    labelled(&mut h, "Default: Home/test");
    assert_eq!(state(&h).1, None, "clicked again, there is none");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_up_key_brings_the_last_message_back() {
    let (dir, mut h) = window("recall", vec![says("Hello.")]);
    say(&mut h, "hello");
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    h.event(egui::Event::Text("!".into()));
    settle(&mut h);
    assert_eq!(h.state().chat.draft(), "hello!");
    std::fs::remove_dir_all(dir).unwrap();
}

/// The status bar's keys are those of the field that has the keyboard.
#[test]
fn the_keys_shown_are_the_fields() {
    let (dir, mut h) = window("keys", vec![]);
    let keys = |h: &Harness<'static, App>| -> Vec<&str> {
        pyrite_engine::hints::hints(&h.state().session).into_iter().map(|h| h.label).collect()
    };
    assert!(keys(&h).contains(&"Send"), "{:?}", keys(&h));
    h.key_press(Key::Tab);
    settle(&mut h);
    assert_eq!(keys(&h), ["Run", "Chat", "Close"]);
    h.event(egui::Event::Text("set the default model".into()));
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(keys(&h), ["Choose", "Close"]);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(h.state().session.chat.models()[0].default, "chosen in the list");
    assert!(!keys(&h).contains(&"Choose") && !keys(&h).contains(&"Send"));
    std::fs::remove_dir_all(dir).unwrap();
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

/// With the chat, the right panel has seven view buttons: at its usual width they grow a little
/// smaller rather than leave the chat's alone on a second row.
#[test]
fn the_right_panels_buttons_stay_on_one_row() {
    let dir = fresh_dir("chat-one-row");
    std::fs::write(dir.join("Note.md"), "A note.").unwrap();
    let mut s = Session::new(Document::new());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir})).unwrap();
    s.run("file.open", &json!({"path": dir.join("Note.md")})).unwrap();
    // A laptop's window: the panels docked, not drawers.
    let mut h = Harness::builder().with_size(egui::vec2(1300.0, 820.0)).build_ui_state(frame, App::new(s));
    h.state_mut().connect = Some(Box::new(|_, _| Box::new(Script::new(Vec::new()))));
    h.run_steps(2);
    h.state_mut().run("workspace.showBacklinks", json!({}));
    h.run_steps(30);
    let top = |h: &Harness<'static, App>, label: &str| h.get_all_by_label(label).last().unwrap().rect().top();
    let first = top(&h, "Show Backlinks");
    let chat = top(&h, "Show Chat");
    assert!((first - chat).abs() < 1.0, "the chat's button on the backlinks' row: {first} {chat}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Asks first: the change shows above the field, its lines removed and written; Allow makes
/// it, and "Put back" on its line under the steps puts it back. The conversation is kept in the
/// vault, and comes back from the list of those kept.
#[test]
fn a_change_is_asked_made_put_back_and_kept() {
    let edit = calls("edit_note", json!({"path": "Choir/Spring.md", "old": "May", "new": "June"}));
    let (dir, mut h) = window("change", vec![edit, says("Changed.")]);
    let note = || std::fs::read_to_string(dir.join("Choir/Spring.md")).unwrap();
    say_and_settle(&mut h, "Move the concert to June");
    assert_eq!(h.state().session.chat.questions.len(), 1, "{:?}", h.state().chat.records());
    assert!(h.query_by_label("- May").is_some() && h.query_by_label("+ June").is_some(), "the change shows");
    assert_eq!(note(), "The concert is in May.");
    labelled(&mut h, "Allow");
    assert_eq!(note(), "The concert is in June.");
    assert!(h.state().session.chat.questions.is_empty());
    assert_eq!(h.state().session.chat.put_back.len(), 1);
    labelled(&mut h, "Put back");
    assert_eq!(note(), "The concert is in May.");
    assert!(h.state().session.chat.put_back.is_empty());
    assert!(matches!(h.state().chat.records().last(), Some(Record::PutBack(_))));

    let kept = h.state().session.conversations();
    assert_eq!(kept.len(), 1, "kept in the vault");
    assert_eq!(kept[0].title, "Move the concert to June");
    h.state_mut().run("chat.new", json!({}));
    settle(&mut h);
    assert!(h.state().chat.records().is_empty());
    h.state_mut().run("chat.history", json!({"id": kept[0].id}));
    settle(&mut h);
    assert!(matches!(h.state().chat.records().last(), Some(Record::PutBack(_))), "it comes back whole");
    h.run_steps(30);
    h.run();
    std::fs::remove_dir_all(dir).unwrap();
}

/// A note deleted is asked with where it goes and what links to it, and without « always »;
/// put back, it is where it was.
#[test]
fn a_note_deleted_is_asked_each_time_and_put_back() {
    let delete = calls("delete_note", json!({"path": "Choir/Spring.md"}));
    let (dir, mut h) = window("delete", vec![delete, says("Deleted.")]);
    std::fs::write(dir.join("A note with a long name that links to it.md"), "[[Spring]]").unwrap();
    h.state_mut().run("vault.refresh", json!({}));
    h.state_mut().run("chat.setMode", json!({"mode": "auto"}));
    say_and_settle(&mut h, "Delete the note about spring");
    for label in ["Allow? Deletes Spring", "It goes to the vault's trash", "Allow", "Refuse"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    assert!(h.query_by_label_contains("Notes that link to it: A note with").is_some());
    assert!(h.query_by_label_contains("Waiting for the model").is_none(), "it waits for the person");
    assert!(h.query_by_label("Always in this conversation").is_none());
    labelled(&mut h, "Allow");
    assert!(!dir.join("Choir/Spring.md").exists());
    labelled(&mut h, "Put back");
    assert_eq!(std::fs::read_to_string(dir.join("Choir/Spring.md")).unwrap(), "The concert is in May.");
    std::fs::remove_dir_all(dir).unwrap();
}

fn say_and_settle(h: &mut Harness<'static, App>, text: &str) {
    // A click elsewhere took the keyboard.
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).last().unwrap().focus();
    settle(h);
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).last().unwrap().type_text(text);
    settle(h);
    h.key_press(Key::Enter);
    settle(h);
}

/// How full the model is shows beside its name; `/compact` sums the conversation up for it, which a
/// line says and unfolds; `/export` makes a note of the whole, in a tab of its own.
#[test]
fn a_conversation_is_summed_up_and_made_a_note() {
    let (dir, mut h) = window("long", vec![says("In May."), says("They asked when.")]);
    assert!(h.query_by_label("1 k").is_none(), "nothing said, nothing to say");
    h.state_mut().run("chat.setContext", json!({"thousands": 10}));
    say(&mut h, "When is the concert?");
    let held = h.state().session.chat.held;
    assert_eq!(h.state().session.chat.room, Some(10_000));
    let shown = format!("{}%", held / 100);
    assert!(h.query_by_label(&shown).is_some(), "{shown}");
    // The next answer of the script is the first one again: each conversation has its own.
    say_and_settle(&mut h, "/compact the dates");
    let summary = |r: &Record| matches!(r, Record::Compacted { .. });
    assert!(h.state().chat.records().iter().any(summary), "{:?}", h.state().chat.records());
    assert!(h.query_by_label("Summed up for the model").is_some());
    let lines = h.state().chat.lines().len();
    labelled(&mut h, "Summed up for the model");
    assert_eq!(h.state().chat.lines().len(), lines + 1, "what the model is told");
    say_and_settle(&mut h, "/compact");
    assert_eq!(h.state().chat.records().iter().filter(|r| summary(r)).count(), 1, "nothing was said since");

    say_and_settle(&mut h, "/export The concert");
    let s = &h.state().session;
    assert!(s.tab.path.as_ref().is_some_and(|p| p.ends_with("The concert.md")), "{:?}", s.status);
    assert_eq!(s.tab.doc.plain_text(), "> When is the concert?\n\nIn May.");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A dream proposes and changes nothing; the chat says how many wait, and the list has the change,
/// why, and the answers. Refused with a reason, accepted, and after a restart: the vault has what
/// was accepted, and put back from its conversation.
#[test]
fn what_a_dream_proposes_is_reviewed_in_the_chat() {
    let edit = json!({"path": "Choir/Spring.md", "old": "May", "new": "June", "why": "You said June"});
    let create = json!({"path": "Choir/June", "text": "A new note", "why": "A place for it"});
    let replies = vec![calls("edit_note", edit).and_calls("create_note", create), says("Two changes.")];
    let (dir, mut h) = window("dream", replies.clone());
    let note = || std::fs::read_to_string(dir.join("Choir/Spring.md")).unwrap();
    h.state_mut().run("chat.setMode", json!({"mode": "auto"}));
    say_and_settle(&mut h, "/dream");
    assert_eq!(h.state().session.chat.proposals.len(), 2, "{:?}", h.state().chat.records());
    assert_eq!(note(), "The concert is in May.");
    assert!(h.query_by_label("Proposes: Edits Spring").is_some());

    // Another day.
    drop(h);
    let mut h = window_on(&dir, Vec::new());
    labelled(&mut h, "Proposals to review: 2");
    for label in ["Edits Spring", "You said June", "- May", "+ June", "Creates June", "+ A new note"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    // The first card's first button has the keyboard: Enter accepts it.
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(note(), "The concert is in June.");
    assert_eq!(h.state().session.chat.proposals.len(), 1);
    labelled(&mut h, "Refuse, and say why");
    h.event(egui::Event::Text("no new notes".into()));
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    let told = pyrite_harness::Decision::Refused(Some("no new notes".into()));
    let lines = h.state().session.read_conversation(&h.state().session.dreams()[0]).unwrap();
    let decided = |r: &Record| matches!(r, Record::Decided { decision, .. } if *decision == told);
    assert!(pyrite_assistant::records_of(&lines).iter().any(decided), "{lines:?}");
    assert!(h.query_by_label("Nothing to review").is_some());
    assert!(!dir.join("Choir/June.md").exists());

    let dream = h.state().session.dreams().first().cloned().unwrap();
    h.key_press(Key::Escape);
    settle(&mut h);
    h.state_mut().run("chat.history", json!({"id": dream}));
    settle(&mut h);
    assert!(h.query_by_label("Creates June, refused").is_some());
    labelled(&mut h, "Put back");
    assert_eq!(note(), "The concert is in May.");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Asked for in the settings, a dream begins by itself when the window is left alone, beside the conversation, and
/// once a day; what it proposes waits with the others.
#[test]
fn a_dream_begins_by_itself_when_the_window_is_left_alone() {
    let edit = json!({"path": "Choir/Spring.md", "old": "May", "new": "June", "why": "You said June"});
    let fact = json!({"fact": "Marta is the pianist", "why": "You said it"});
    let replies = vec![calls("edit_note", edit).and_calls("remember", fact), says("Two changes.")];
    let (dir, mut h) = window("night", replies);
    let dreams = |h: &Harness<'static, App>| h.state().session.dreams().len();
    h.state_mut().chat.leave_alone();
    settle(&mut h);
    assert_eq!(dreams(&h), 0, "nobody asked for it");
    h.state_mut().run("chat.setDreaming", json!({}));
    settle(&mut h);
    assert!(h.query_all_by_label_contains("goes to test, at http://127.0.0.1:1/v1").next().is_some());
    labelled(&mut h, "Dream by Itself");
    h.key_press(Key::Escape);
    settle(&mut h);
    assert_eq!(dreams(&h), 0, "somebody is there");
    h.state_mut().chat.leave_alone();
    settle(&mut h);
    assert_eq!(dreams(&h), 1);
    assert!(h.state().chat.records().is_empty(), "the conversation shown is the person's");
    assert_eq!(h.state().session.chat.proposals.len(), 2);
    assert!(h.state().session.status.contains("dreamt"), "{}", h.state().session.status);
    h.state_mut().chat.leave_alone();
    settle(&mut h);
    assert_eq!(dreams(&h), 1, "once a day");
    // What it proposed to remember is accepted, and shows.
    labelled(&mut h, "Proposals to review: 2");
    assert!(h.query_by_label("Remembers: Marta is the pianist").is_some());
    let accept = h.query_all_by_label("Accept").last().unwrap().rect().center();
    click(&mut h, accept);
    settle(&mut h);
    assert_eq!(h.state().session.remembered(), ["Marta is the pianist"]);
    labelled(&mut h, "Back to the conversation");
    labelled(&mut h, "Remembers: 1");
    assert!(h.state().session.tab.doc.plain_text().contains("- Marta is the pianist"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// What is typed to say why one change is refused goes there, and decides on no other: a space
/// would press the button that has the keyboard. A key held decides on one card.
#[test]
fn a_reason_typed_accepts_nothing_else() {
    let edit = |old: &str| calls("edit_note", json!({"path": "Choir/Spring.md", "old": old, "new": "x", "why": "why"}));
    let replies = vec![edit("The"), edit("concert"), edit("May"), says("Three.")];
    let (dir, mut h) = window("reason", replies);
    let note = || std::fs::read_to_string(dir.join("Choir/Spring.md")).unwrap();
    say_and_settle(&mut h, "/dream");
    labelled(&mut h, "Proposals to review: 3");
    let first = h.query_all_by_label("Refuse, and say why").next().unwrap().rect().center();
    click(&mut h, first);
    settle(&mut h);
    for _ in 0..3 {
        h.key_down(Key::Space);
        h.event(egui::Event::Text(" ".into()));
        settle(&mut h);
        h.key_up(Key::Space);
        settle(&mut h);
    }
    assert_eq!((h.state().session.chat.proposals.len(), note().as_str()), (3, "The concert is in May."));
    h.key_press(Key::Escape);
    settle(&mut h);

    // Enter, held: one card.
    h.state_mut().run("chat.review", json!({}));
    settle(&mut h);
    h.key_down(Key::Enter);
    settle(&mut h);
    for _ in 0..5 {
        let (key, modifiers) = (Key::Enter, egui::Modifiers::NONE);
        h.event(egui::Event::Key { key, physical_key: None, pressed: true, repeat: true, modifiers });
        settle(&mut h);
    }
    assert_eq!(h.state().session.chat.proposals.len(), 2, "{}", note());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Shift+Tab in the field goes round the modes; the button says the mode.
#[test]
fn shift_tab_goes_round_the_modes() {
    let (dir, mut h) = window("modes", Vec::new());
    assert!(h.query_by_label("Asks first").is_some());
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).last().unwrap().focus();
    settle(&mut h);
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Tab);
    settle(&mut h);
    assert_eq!(h.state().session.chat.mode(), pyrite_engine::chat::ChatMode::Auto);
    assert!(h.query_by_label("Auto").is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

/// `/` in the chat lists the chat's commands over the field, the vault's own among them: typing
/// narrows them, Tab completes, Escape puts the list away and nothing else, Enter runs. A
/// command of the vault's shows as it was typed; the model is given its prompt.
#[test]
fn a_slash_offers_the_chats_commands_and_the_vaults() {
    let (dir, mut h) = window("slash", vec![says("Five points.")]);
    let agents =
        "Be brief.\n\n/sum-up Sum up the open note in $ARGUMENTS points.\n\n/new Mine.\n\n/fix Fix the spelling.\n";
    std::fs::write(dir.join("AGENTS.md"), agents).unwrap();
    let typed = |h: &mut Harness<'static, App>, text: &str| {
        h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).last().unwrap().type_text(text);
        settle(h);
    };
    let shows = |h: &Harness<'static, App>, label: &str| h.query_by_label(label).is_some();
    typed(&mut h, "/");
    assert!(shows(&h, "/model  Set the Chat's Model") && shows(&h, "/new  New Conversation"));
    assert_eq!(h.query_all_by_label_contains("/").count(), 6, "as many as the setting says");
    typed(&mut h, "s");
    assert!(shows(&h, "/sum-up  Sum up the open note in … points.") && shows(&h, "/stop  Stop the Answer"));
    assert!(!shows(&h, "/fix  Fix the spelling."));

    // Escape: the list goes, the chat and what is typed stay.
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(!shows(&h, "/stop  Stop the Answer"));
    assert_eq!(h.state().chat.draft(), "/s");
    assert!(h.state().session.workspace.right_sidebar && h.state().chat.has_keyboard(&h.ctx));

    // Up goes to the next one, Tab writes its name; what follows it fills the prompt.
    h.state_mut().chat.take_line();
    typed(&mut h, "/s");
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    h.key_press(Key::Tab);
    settle(&mut h);
    assert_eq!(h.state().chat.draft(), "/sum-up ");
    typed(&mut h, "5");
    h.key_press(Key::Enter);
    settle(&mut h);
    let said = Record::Command { typed: "/sum-up 5".into(), prompt: "Sum up the open note in 5 points.".into() };
    assert_eq!(h.state().chat.records().first(), Some(&said));
    assert_eq!(h.state().chat.records().get(1), Some(&Record::Assistant("Five points.".into())));
    assert!(shows(&h, "Follows AGENTS.md"), "the person sees that the vault instructs the assistant");

    // Pyrite's own names win over the vault's; a click takes a row.
    typed(&mut h, "/new");
    h.get_by_label("/new  New Conversation").click();
    settle(&mut h);
    assert!(h.state().chat.records().is_empty() && h.state().chat.draft().is_empty());
    // A name nobody knows is a message.
    typed(&mut h, "/etc is a folder");
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().chat.records().first(), Some(&Record::User("/etc is a folder".into())));
    std::fs::remove_dir_all(dir).unwrap();
}
