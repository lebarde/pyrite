//! What the modules draw, in the window: laid out, pressed, kept, and never waited for.

use super::*;
use crate::embeds::Shown;
use crate::widgets::{Act, Shot};

/// A vault with a note of books, one of tasks, and `Home.md` that asks about them, open.
fn library(name: &str, home: &str) -> (std::path::PathBuf, Harness<'static, App>) {
    let dir = fresh_dir(name);
    for (note, text) in [
        ("Dune.md", "---\nrating: 9\n---\n#book by [[Frank]]\n"),
        ("Emma.md", "---\nrating: 8\n---\n#book\n"),
        ("Todo.md", "# Today\n- [ ] paint 📅 2026-01-05\n- [ ] sweep 🔁 every day 📅 2026-01-06\n"),
        ("Home.md", home),
    ] {
        std::fs::write(dir.join(note), text).unwrap();
    }
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Home.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(900.0, 900.0)).build_ui_state(frame, App::new(s));
    h.run();
    (dir, h)
}

/// What a module drew under line `block`, and where.
fn drawn(h: &Harness<'static, App>, block: usize) -> Option<(egui::Rect, std::sync::Arc<Shot>)> {
    h.state().editor.embeds_at(block).into_iter().find_map(|(r, shown)| match shown {
        Shown::Widget(shot) => Some((r, shot)),
        _ => None,
    })
}

const BOOKS: &str = "```dataview\nTABLE rating FROM #book SORT rating DESC\n```\n\nend\n";

#[test]
fn a_query_shows_its_table_in_place_of_its_code() {
    let (dir, mut h) = library("widget-table", BOOKS);
    let (_, shot) = drawn(&h, 0).expect("a table");
    assert_eq!(shot.texts(), ["File (2)", "rating", "Dune", "9", "Emma", "8"]);
    // The caret in it: the query shows, the table under it.
    h.state_mut().run("select.set", json!({"anchor": {"block": 1, "off": 0}}));
    h.run();
    assert!(drawn(&h, 0).is_none() && drawn(&h, 2).is_some());
    // Turned off, it is code again.
    h.state_mut().run("caret.docEnd", json!({}));
    h.state_mut().run("plugins.setCorePlugin", json!({"plugin": "dataview", "on": false}));
    h.run();
    assert!(drawn(&h, 0).is_none() && drawn(&h, 2).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_link_in_a_table_opens_its_note() {
    let (dir, mut h) = library("widget-link", BOOKS);
    let (r, shot) = drawn(&h, 0).unwrap();
    let hit = shot.hits().into_iter().find(|h| h.label == "Dune").expect("a link");
    click(&mut h, r.min + hit.rect.center().to_vec2());
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Dune.md")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ticked where it is listed, a task changes in its note, its next one is written, and the list says
/// so.
#[test]
fn a_task_ticked_in_a_list_is_ticked_in_its_note() {
    let (dir, mut h) = library("widget-task", "```tasks\nnot done\nsort by path\n```\n\nend\n");
    let (r, shot) = drawn(&h, 0).unwrap();
    let boxes: Vec<_> =
        shot.hits().into_iter().filter(|h| matches!(&h.act, Act::Run(a) if a.command == "ext.tasks.toggle")).collect();
    assert_eq!(boxes.len(), 2, "{:?}", shot.texts());
    click(&mut h, r.min + boxes[1].rect.center().to_vec2());
    h.run();
    let text = std::fs::read_to_string(dir.join("Todo.md")).unwrap();
    assert!(
        text.contains("- [ ] sweep 🔁 every day 📅 2026-01-07\n- [x] sweep 🔁 every day 📅 2026-01-06 ✅ "),
        "{text}"
    );
    let (_, shot) = drawn(&h, 0).unwrap();
    assert!(shot.texts().iter().any(|t| t.contains("2026-01-07")), "{:?}", shot.texts());
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Home.md")), "the list stays open");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What is drawn is kept: a frame that changes nothing asks no module anything.
#[test]
fn a_block_s_frame_asks_nothing_twice() {
    let (dir, mut h) = library("widget-kept", BOOKS);
    h.run_steps(3);
    let drawn = h.state().editor.drawings.drawn;
    h.run_steps(10);
    assert_eq!(h.state().editor.drawings.drawn, drawn);
    assert!(h.state().session.vault_job().is_none(), "nor is the vault read again");
    h.state_mut().run("caret.docStart", json!({}));
    h.state_mut().run("caret.docEnd", json!({}));
    h.run_steps(3);
    assert_eq!(h.state().editor.drawings.drawn, drawn, "a caret that moves changes no answer");
    let _ = std::fs::remove_dir_all(&dir);
}

/// With modules on and their blocks on the screen, a window nobody touches sleeps.
#[test]
fn a_window_with_modules_on_goes_to_sleep() {
    let (dir, mut h) = library("widget-asleep", BOOKS);
    // `run` fails when the window still asks for frames after many.
    h.run();
    let asks = h.output().viewport_output.values().map(|v| v.repaint_delay).min().unwrap();
    assert!(asks > std::time::Duration::from_secs(1), "{asks:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fields and dates are dressed: the marks of a field hide, and come back under the caret.
#[test]
fn a_field_s_marks_hide_away_from_the_caret() {
    let (dir, mut h) = library("widget-field", "one [key:: a value] here (gone:: kept)\n\nend\n");
    let shown = |h: &Harness<'static, App>| h.state().editor.lines[0].shown_text().to_string();
    assert_eq!(shown(&h), "one key: a value here kept");
    h.state_mut().run("select.set", json!({"anchor": {"block": 0, "off": 8}}));
    h.run();
    assert_eq!(shown(&h), "one [key:: a value] here kept", "the field the caret is in");
    h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
    h.run();
    assert_eq!(shown(&h), "one [key:: a value] here (gone:: kept)");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A long table is laid out some rows a frame, its height guessed meanwhile, and ends whole.
#[test]
fn a_long_table_is_laid_out_over_some_frames() {
    let (dir, mut h) = library(
        "widget-long",
        "```dataview\nTABLE WITHOUT ID n FROM \"Dune\" FLATTEN list(1,2,3,4,5,6,7,8,9,10) AS a FLATTEN list(1,2,3,4,5,6,7,8,9,10) AS b FLATTEN list(1,2,3,4,5) AS n\n```\n\nend\n",
    );
    h.run();
    let (r, shot) = drawn(&h, 0).unwrap();
    assert_eq!(shot.texts().len(), 501);
    assert!((r.height() - shot.size.y).abs() < 1.0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The folder and the window of a vault of `notes`, the module `on` turned on, the first note open.
fn with_module(name: &str, on: &str, notes: &[(&str, &str)]) -> (std::path::PathBuf, Harness<'static, App>) {
    let dir = fresh_dir(name);
    for (note, text) in notes {
        std::fs::write(dir.join(note), text).unwrap();
    }
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("plugins.setCorePlugin", &json!({"plugin": on, "on": true})).unwrap();
    s.run("file.open", &json!({"path": notes[0].0})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(1000.0, 700.0)).build_ui_state(frame, App::new(s));
    h.run();
    (dir, h)
}

const BOARD: &str =
    "---\nkanban-plugin: board\n---\n## To do\n\n- [ ] paint\n- [ ] sweep\n\n## Done\n\n**Complete**\n- [x] old\n";

/// The middle of a card (its box to tick, in a column of done ones, has its name too).
fn card_at(h: &Harness<'static, App>, card: &str) -> egui::Pos2 {
    h.get_by_role_and_label(egui::accesskit::Role::Button, card).rect().center()
}

/// A card is dragged to another column: the note says so, one step to undo; dropped where it was,
/// nothing changes.
#[test]
fn a_card_is_dragged_to_another_column() {
    let (dir, mut h) = with_module("widget-board", "kanban", &[("Board.md", BOARD)]);
    let at = card_at;
    let (paint, sweep, old) = (at(&h, "paint"), at(&h, "sweep"), at(&h, "old"));
    assert!(paint.x < old.x && paint.y < sweep.y);
    let before = h.state().session.tab.doc.plain_text();
    drag(&mut h, paint, paint + egui::vec2(20.0, 4.0));
    assert_eq!(h.state().session.tab.doc.plain_text(), before);
    drag(&mut h, paint, old + egui::vec2(0.0, 30.0));
    let text = h.state().session.tab.doc.plain_text();
    assert!(text.trim_end().ends_with("- [x] old\n- [x] paint"), "{text}");
    assert_eq!(h.state().session.undo_labels(), ["Move a card"]);
    assert!(at(&h, "paint").x > at(&h, "sweep").x);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A card is written in a form that asks its text only, and its menu is reached with the keyboard.
#[test]
fn a_card_is_added_and_a_menu_opened_without_the_mouse() {
    let (dir, mut h) = with_module("widget-card", "kanban", &[("Board.md", BOARD)]);
    h.get_all_by_label("Add a card").next().unwrap().click();
    h.run();
    let (id, form) = h.state().palette.as_ref().and_then(|p| p.params.as_ref()).expect("a form");
    assert_eq!((*id, form.len(), form[0].name.as_str()), ("ext.kanban.addCard", 1, "text"));
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).last().unwrap().focus();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).last().unwrap().type_text("buy nails");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette.is_none());
    assert!(h.state().session.tab.doc.plain_text().contains("- [ ] sweep\n- [ ] buy nails\n"));
    h.get_by_label("buy nails").focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.get_by_label("Archive the card").click();
    h.run();
    let text = h.state().session.tab.doc.plain_text();
    assert!(text.trim_end().ends_with("## Archive\n\n- [ ] buy nails"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a template must know is asked in a form, then it is written.
#[test]
fn a_template_s_questions_are_a_form() {
    let notes = [("Day.md", ""), ("T.md", "By <% tp.system.prompt(\"Who?\") %>.\n")];
    let (dir, mut h) = with_module("widget-ask", "templater", &notes);
    h.state_mut().run("ext.templater.insert", json!({"template": "T"}));
    h.run_steps(10);
    let form = h.state().palette.as_ref().and_then(|p| p.params.as_ref()).expect("a form");
    assert_eq!(form.1.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Who?"]);
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().focus();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("Ana");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text().trim_end(), "By Ana.");
    // Without a template, which one: a list to choose from, then its questions.
    h.state_mut().run("ext.templater.insert", json!({}));
    h.run_steps(10);
    let choices = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).expect("a list");
    assert_eq!(choices.items, ["Day.md", "T.md"]);
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let form = h.state().palette.as_ref().and_then(|p| p.params.as_ref()).expect("a form");
    assert_eq!(form.1.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Who?"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A snippet's switches are the window's, in the panel; a click runs the module's command.
#[test]
fn a_field_in_a_panel_is_a_control() {
    let (dir, mut h) = with_module("widget-control", "style-settings", &[("A.md", "a\n")]);
    let css = "/* @settings\nname: Mine\nid: mine\nsettings:\n    -\n        id: big\n        title: Big text\n        type: class-toggle\n*/\nbody.big editor p { font-size: 40px }";
    h.state_mut().run("appearance.addSnippet", json!({"name": "mine", "css": css}));
    h.state_mut().run("ext.style-settings.show", json!({}));
    h.run_steps(10);
    let height = |h: &Harness<'static, App>| h.state().editor.lines[0].rect().height();
    let small = height(&h);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Big text").click();
    h.run();
    assert!(height(&h) > small + 10.0, "{small} {}", height(&h));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file's icon shows before its name, and its menu has what the modules add to it.
#[test]
fn an_icon_is_chosen_from_the_explorer() {
    let (dir, mut h) = with_module("widget-icon", "icons", &[("A.md", "a\n")]);
    h.state_mut().run("workspace.showExplorer", json!({}));
    h.run();
    let row = h.get_all_by_label("A").next().unwrap().rect().center();
    press(&mut h, row, egui::PointerButton::Secondary, Modifiers::NONE);
    h.run();
    h.get_by_label("Choose an icon").click();
    h.run();
    let form = h.state().palette.as_ref().and_then(|p| p.params.as_ref()).expect("a form");
    assert_eq!(form.1.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["icon"], "the file is known");
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("🌱");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.file_icon("A.md").as_deref(), Some("🌱"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A board is worked on in Reading view too: its text isn't what shows.
#[test]
fn a_board_is_changed_in_reading_view() {
    let (dir, mut h) = with_module("widget-reading", "kanban", &[("Board.md", BOARD)]);
    h.state_mut().run("workspace.setViewMode", json!({"mode": "reading"}));
    h.run();
    let (paint, old) = (card_at(&h, "paint"), card_at(&h, "old"));
    drag(&mut h, paint, old + egui::vec2(0.0, 30.0));
    assert!(h.state().session.tab.doc.plain_text().trim_end().ends_with("- [x] paint"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A query in a line shows its answer; the caret on it, the query.
#[test]
fn a_query_in_a_line_shows_its_answer_until_the_caret_touches_it() {
    let (dir, mut h) = with_module(
        "widget-inline",
        "dataview",
        &[("A.md", "---\nrating: 9\n---\nIt has `= this.rating + 1`, yes\n\nend\n")],
    );
    h.state_mut().run("caret.docEnd", json!({}));
    h.run();
    let shown = |h: &Harness<'static, App>| h.state().editor.lines[0].shown_text().to_string();
    assert_eq!(shown(&h), "It has 10, yes");
    h.state_mut().run("select.set", json!({"anchor": {"block": 0, "off": 10}}));
    h.run();
    assert_eq!(shown(&h), "It has `= this.rating + 1`, yes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The atlas is made again once the fonts are there: what the first frame laid out is laid out again,
/// however little it held (the first look at a board showed bits of letters).
#[test]
fn an_atlas_made_again_while_nearly_empty_is_noticed() {
    let ctx = egui::Context::default();
    let mut look = crate::look::Look::new(Default::default());
    let mut key = || {
        let mut key = 0;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            look.watch_atlas(ui.ctx());
            key = look.fonts_key();
            look.atlas_used(ui.ctx());
        });
        out.textures_delta.clear();
        key
    };
    key();
    let before = key();
    assert_eq!(key(), before, "the same atlas");
    crate::look::install_fonts(&ctx);
    assert_ne!(key(), before, "a new one, as empty as the last");
}

/// Not even where the vault lets pictures come from the internet: an address can carry away what a
/// module read. The address shows instead.
#[test]
fn what_a_module_draws_loads_nothing_from_afar() {
    let home = "```dataview\nTABLE \"![x](http://127.0.0.1:9/secret.png)\" FROM #book\n```\n\nend\n";
    let (dir, mut h) = library("widget-offline", home);
    h.state_mut().run("embed.setRemotePictures", json!({"value": "always"}));
    assert!(h.state().session.remote_allowed(None), "the vault lets them");
    // Drawn again, now that it does.
    for on in [false, true] {
        h.state_mut().run("plugins.setCorePlugin", json!({"plugin": "dataview", "on": on}));
        h.run_steps(5);
    }
    assert!(drawn(&h, 0).is_some());
    assert_eq!(h.state().editor.drawings.pictures_fetched(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same over a vault large enough for its blocks to be drawn on another thread: they end, each
/// once, and nothing moves after.
#[test]
fn a_window_over_a_large_vault_goes_to_sleep() {
    let dir = fresh_dir("widget-large");
    for i in 0..700 {
        std::fs::write(dir.join(format!("N{i}.md")), format!("#book\n- [ ] task {i}\n")).unwrap();
    }
    let home = "```dataview\nLIST FROM #book LIMIT 3\n```\n\n```tasks\nnot done\nlimit 3\n```\n\n`= length(this.file.tasks)`\n\nend\n";
    std::fs::write(dir.join("Home.md"), home).unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Home.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(900.0, 900.0)).build_ui_state(frame, App::new(s));
    let start = std::time::Instant::now();
    while (h.state().editor.drawings.at_work() || h.state().editor.drawings.drawn < 2) && start.elapsed().as_secs() < 20
    {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!h.state().editor.drawings.at_work());
    h.run_steps(5);
    let drawn = h.state().editor.drawings.drawn;
    // A thread gives its result, then asks for a frame: on a busy machine that comes late, even once
    // the window sleeps. At rest is five frames in a row that ask for none; one that draws itself
    // without end never has them.
    let mut quiet = 0;
    while quiet < 5 && start.elapsed().as_secs() < 30 {
        h.step();
        let asks = h.output().viewport_output.values().map(|v| v.repaint_delay).min().unwrap();
        quiet = if asks > std::time::Duration::from_secs(1) { quiet + 1 } else { 0 };
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(quiet, 5, "the window rests");
    assert_eq!(h.state().editor.drawings.drawn, drawn);
    let _ = std::fs::remove_dir_all(&dir);
}
