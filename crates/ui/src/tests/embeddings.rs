//! The model that reads the notes for the map: chosen in the settings, read beside the window. The network is never
//! reached here: what would go on it is stopped one press before.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::App;
use crate::tests::graph::{told_vault, wait_for};
use crate::tests::harness;

fn window(name: &str) -> (std::path::PathBuf, Harness<'static, App>) {
    let (dir, mut s) = told_vault(name);
    // (Beside the vault's notes: a dot folder isn't read.)
    s.embeddings.keep_in(&dir.join(".settings"), &dir.join(".cache"));
    let mut h = harness(s);
    // (Its connectors are the assistant's.)
    h.state_mut().connect = Some(Box::new(|_, _| Box::new(pyrite_harness::testing::Script::default())));
    h.run_steps(3);
    (dir, h)
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_all_by_label(label).last().unwrap_or_else(|| panic!("{label}")).click();
    h.run_steps(4);
}

fn shows(h: &Harness<'static, App>, words: &str) -> bool {
    h.query_all_by_label_contains(words).next().is_some()
}

/// A tiny model of `pyrite-embed`'s tests.
fn tiny() -> String {
    format!("{}/../embed/src/tests/table", env!("CARGO_MANIFEST_DIR"))
}

/// Nothing goes on the network before the button under the words that say what it means.
#[test]
fn a_download_and_a_server_are_asked_about_first() {
    let (dir, mut h) = window("asked");
    h.state_mut().run("embeddings.use", json!({}));
    h.run_steps(4);
    assert!(h.state().settings.is_some() && shows(&h, "the lightest"));
    for ways in ["Granite 97M", "Download…: Granite 97M"] {
        press(&mut h, ways);
        assert!(shows(&h, "Hugging Face, which sees"), "{ways}");
        assert!(h.state().session.embeddings.errand.is_none() && h.state().session.embeddings.doing.is_none());
        press(&mut h, "Cancel");
        assert!(!shows(&h, "Hugging Face, which sees"), "{ways}");
    }
    press(&mut h, "From a server…");
    press(&mut h, "+ Ollama");
    h.event(egui::Event::Text("nomic-embed-text".into()));
    h.run_steps(4);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(shows(&h, "The text of every note of this vault goes to http://127.0.0.1:11434/v1"));
    assert_eq!(h.state().session.embedding_model(), None);
    press(&mut h, "Send the notes");
    assert_eq!(h.state().session.embedding_model(), Some("Ollama/nomic-embed-text"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Under what the words found, what is near in meaning, a moment later, without the map being drawn; a click opens it.
#[test]
fn the_search_pane_finds_by_meaning_too() {
    let (dir, mut h) = window("meant");
    h.state_mut().run("workspace.showSearch", json!({"query": "bread"}));
    h.run_steps(10);
    assert!(!shows(&h, "Near in Meaning") && !shows(&h, "Search by Meaning"), "no model yet");
    h.state_mut().run("embeddings.addFolder", json!({"path": tiny()}));
    wait_for(&mut h, |a| a.session.embedding_model().is_some());
    h.state_mut().settings = None;
    // (Words the notes don't hold together: only the model answers.)
    h.state_mut().run("workspace.showSearch", json!({"query": "flour stars pedal"}));
    wait_for(&mut h, |a| !a.session.embeddings.is_sought() && a.session.embeddings.is_loaded());
    h.run_steps(4);
    assert!(h.state().search.results().is_empty() && shows(&h, "No matches"));
    assert!(shows(&h, "Near in Meaning"));
    assert!(pyrite_engine::vault_map::shown(&h.state().session).is_none(), "no map for it");
    let first =
        pyrite_engine::embeddings::search::found(&h.state().session, "flour stars pedal").unwrap().notes[0].clone();
    let name = first.path.trim_end_matches(".md").to_string();
    h.get_all_by_label(&name).last().unwrap().click();
    h.run_steps(6);
    assert!(h.state().session.tab.path.as_ref().unwrap().ends_with(&first.path));
    // Operators say exactly what is wanted; and it can be turned off.
    h.state_mut().run("workspace.showSearch", json!({"query": "path:x flour"}));
    h.run_steps(30);
    assert!(!shows(&h, "Near in Meaning"));
    h.state_mut().run("search.setMeaning", json!({"value": false}));
    h.state_mut().run("workspace.showSearch", json!({"query": "flour stars pedal"}));
    h.run_steps(30);
    assert!(!shows(&h, "Near in Meaning"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder's model is tried beside the window, used, and draws the map; back to the words by a click.
#[test]
fn a_folders_model_draws_the_map_beside_the_window() {
    let (dir, mut h) = window("read");
    h.state_mut().run("graph.openMap", json!({}));
    wait_for(&mut h, |a| a.graph.on_map());
    let model =
        |a: &App| pyrite_engine::vault_map::shown(&a.session).map(|m| m.model().to_string()).unwrap_or_default();
    assert_eq!(model(h.state()), "");
    h.state_mut().run("embeddings.addFolder", json!({"path": tiny()}));
    wait_for(&mut h, move |a| model(a).starts_with("table@"));
    assert!(h.state().session.embeddings.is_loaded());
    h.state_mut().run("map.search", json!({"query": "bread"}));
    wait_for(&mut h, |a| a.session.vault_map.question.is_some());
    // It rests when the map does.
    h.run_steps(400);
    assert!(h.try_run().is_ok(), "the window sleeps");
    h.state_mut().run("embeddings.use", json!({}));
    h.run_steps(4);
    press(&mut h, "None: the notes' own words");
    wait_for(&mut h, move |a| model(a).is_empty());
    assert_eq!(h.state().session.embedding_model(), None);
    // One that doesn't work says why, in the settings.
    h.state_mut().run("embeddings.addFolder", json!({"path": dir.to_string_lossy()}));
    h.run_steps(4);
    assert_eq!(h.state().session.embedding_model(), None);
    let _ = std::fs::remove_dir_all(&dir);
}
