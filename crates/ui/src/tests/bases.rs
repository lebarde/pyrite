//! Bases: their layouts, their dialogs, their keys.

use super::*;

/// A base in its tab: the arrows select cells (`bases.select`'s keys), Enter edits one, typing
/// and Enter write the note; every layout draws, with nodes of the theme's vocabulary.
#[test]
fn a_base_is_edited_from_the_keyboard_and_drawn_in_each_layout() {
    let (dir, mut s) = vault("base-keys");
    std::fs::create_dir_all(dir.join("Books")).unwrap();
    for (t, status) in [("Dune", "done"), ("Ubik", "todo")] {
        std::fs::write(dir.join(format!("Books/{t}.md")), format!("---\nstatus: {status}\ndone: false\n---\n# {t}\n"))
            .unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("bases.new", &json!({"name": "Library", "folder": ""})).unwrap();
    s.run("bases.setFilter", &json!({"filter": "file.inFolder(\"Books\")", "global": true})).unwrap();
    s.run("bases.setColumns", &json!({"columns": ["file.name", "status", "done"]})).unwrap();
    s.run("bases.setSummary", &json!({"property": "done", "summary": "Checked"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("bases.select", json!({"row": 0, "col": 0}));
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowDown);
    h.run();
    let cursor = h.state().session.tab.base.as_ref().unwrap().cursor.unwrap();
    assert_eq!((cursor.row, cursor.col), (1, 1), "on Ubik's status");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().base_view.is_typing());
    h.event(egui::Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
    h.event(egui::Event::Text("reading".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let ubik = std::fs::read_to_string(dir.join("Books/Ubik.md")).unwrap();
    assert!(ubik.contains("status: reading"), "{ubik}");
    assert!(!h.state().base_view.is_typing());
    for layout in ["bases.viewCards", "bases.viewList", "bases.viewKanban", "bases.viewTable"] {
        h.state_mut().run(layout, json!({}));
        h.run();
    }
    h.state_mut().run("bases.setGroup", json!({"property": "status"}));
    h.state_mut().run("bases.viewKanban", json!({}));
    h.run();
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A base's map view: its notes with a place as pins on the bundled world map; a click on a
/// pin opens its note; the zoom buttons zoom.
#[test]
fn a_base_shows_its_notes_on_a_map_and_a_pin_opens_its_note() {
    let dir = temp_root().join(format!("pyrite-ui-map-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (n, c) in [("Paris", "48.85, 2.35"), ("Tokyo", "35.68, 139.69"), ("Nowhere", "")] {
        let front = if c.is_empty() { String::new() } else { format!("---\ncoordinates: [{c}]\n---\n") };
        std::fs::write(dir.join(format!("{n}.md")), format!("{front}# {n}\n")).unwrap();
    }
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("bases.new", &json!({"name": "Places", "folder": ""})).unwrap();
    s.run("bases.viewMap", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let (pins, zoom) = h.state().base_view.map.shown();
    let mut files: Vec<String> = pins.iter().map(|(f, _)| f.clone()).collect();
    files.sort();
    assert_eq!(files, ["Paris.md", "Tokyo.md"], "both in view at first");
    let paris = pins.iter().find(|(f, _)| f == "Paris.md").map(|(_, p)| *p).unwrap();
    let tokyo = pins.iter().find(|(f, _)| f == "Tokyo.md").map(|(_, p)| *p).unwrap();
    assert!(paris.x < tokyo.x && paris.y < tokyo.y, "Paris west and north of Tokyo");
    h.get_by_label("Zoom In").click();
    h.run();
    assert!(h.state().base_view.map.shown().1 > zoom);
    h.get_by_label("Zoom Out").click();
    h.run();
    let paris = h.state().base_view.map.shown().0.iter().find(|(f, _)| f == "Paris.md").map(|(_, p)| *p);
    click(&mut h, paris.expect("Paris back in view"));
    h.run();
    let open = h.state().session.tab.path.clone().unwrap();
    assert!(open.ends_with("Paris.md"), "{open:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A base on a phone (#35, M20), as Obsidian's: one row, the view's name ▾, ⚙ (sort, filter,
/// group, properties, results), 🔍 (the search field shows), +.
#[test]
fn a_base_on_a_phone() {
    let (dir, mut s) = vault("base-phone");
    s.run("bases.new", &json!({"name": "Books"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    h.run();
    assert!(h.query_by_label("Search").is_some(), "🔍");
    assert!(h.query_by_label("Sort").is_none(), "sorting is under ⚙");
    let row = h.get_by_label("Display").rect().center().y;
    assert!((h.get_by_label("New Item").rect().center().y - row).abs() < 1.0, "one row");
    let rows = h.get_by_label("Display").rect().bottom();
    assert!(rows < 200.0, "the bar is a row, the table right under it: {rows}");
    h.get_by_label("Display").click();
    h.run();
    for label in ["Sort", "Filter", "Group By"] {
        assert!(h.query_by_label_contains(label).is_some(), "{label} under ⚙");
    }
    h.key_press(egui::Key::Escape);
    h.run();
    h.get_by_label("Search").click();
    h.run();
    assert!(h.query_by_label_contains("Search").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A base's dialogs: the filter (a condition added, saved; then the base's own, from All
/// views; Escape leaves it), and a formula, saved with its column.
#[test]
fn a_bases_dialogs_save_what_they_ask() {
    let (dir, mut s) = vault("base-dialogs");
    s.run("bases.new", &json!({"name": "Books"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.run();
    let base = |h: &Harness<'static, App>| h.state().session.tab.base.as_ref().unwrap().clone();
    h.get_by_label("Filter").click();
    h.run();
    h.get_by_label("Add Condition").click();
    h.run();
    h.get_by_label("Save").click();
    h.run();
    let view = base(&h).current().unwrap().filters.clone();
    assert!(view.is_some(), "the view's filter: {view:?}");
    h.get_by_label("Filter").click();
    h.run();
    h.get_by_label("All views").click();
    h.run();
    h.get_by_label("Add Condition").click();
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert!(base(&h).base.filters.is_some(), "the base's filter");
    // Escape closes without saving.
    h.get_by_label("Filter").click();
    h.run();
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Add Condition").is_none());
    // A formula: named, written, saved with its column.
    h.get_by_label("Properties").click();
    h.run();
    h.get_by_label("Add Formula").click();
    h.run();
    let fields = h.get_all_by_role(egui::accesskit::Role::TextInput).count();
    assert!(fields >= 1, "its name");
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().click();
    h.run();
    h.event(egui::Event::Text("twice".into()));
    h.run();
    h.get_by_role(egui::accesskit::Role::MultilineTextInput).click();
    h.run();
    h.event(egui::Event::Text("1 + 1".into()));
    h.run();
    h.get_by_label("Save").click();
    h.run();
    let b = base(&h);
    assert!(b.base.formulas.iter().any(|(n, f)| n == "twice" && f == "1 + 1"), "{:?}", b.base.formulas);
    assert!(b.current().unwrap().order.iter().any(|c| c == "formula.twice"), "its column");
    let _ = std::fs::remove_dir_all(&dir);
}
