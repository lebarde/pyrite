//! Tables typed in as a person types (owner's bugs, 2026-12-02: "plein de bugs dans les
//! tableaux"): each key goes through the window as from the keyboard, its key then its text.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use pyrite_engine::Session;
use serde_json::json;

use crate::App;
use crate::tests::harness;

/// A note in Live Preview, the caret at (`block`, `off`).
fn table_at(text: &str, block: usize, off: usize) -> Harness<'static, App> {
    let mut s = Session::new(pyrite_engine::model::Document::from_text(text).unwrap());
    s.run("select.set", &json!({"anchor": {"block": block, "off": off}, "focus": {"block": block, "off": off}}))
        .unwrap();
    let mut h = harness(s);
    h.run();
    h
}

/// Type `text` as the keyboard does: a space is its key, then its text.
fn type_keys(h: &mut Harness<'static, App>, text: &str) {
    for c in text.chars() {
        if c == ' ' {
            h.key_press(Key::Space);
        }
        h.event(egui::Event::Text(c.to_string()));
        h.run();
    }
}

fn row(h: &Harness<'static, App>, block: usize) -> String {
    h.state().session.tab.doc.block(block).map(|b| b.text.clone()).unwrap_or_default()
}

fn caret(h: &Harness<'static, App>) -> (usize, usize) {
    let f = h.state().session.tab.sel.focus;
    (f.block, f.off)
}

/// A space typed in a new row stays in its cell (owner's bug, 2026-12-02: Space went to the
/// next column).
#[test]
fn a_space_typed_in_a_new_row_stays_in_its_cell() {
    let mut h = table_at("| Pièce | Compositeur |\n| --- | --- |\n| Ave | Mozart |", 2, 15);
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(row(&h, 3), "|  |  |", "Tab at the last cell adds a row");
    type_keys(&mut h, "Ave Maria");
    assert_eq!(row(&h, 3), "| Ave Maria |  |");
    h.key_press(Key::Tab);
    h.run();
    type_keys(&mut h, "Pyrite Team");
    assert_eq!(row(&h, 3), "| Ave Maria | Pyrite Team |");
}

fn key(h: &mut Harness<'static, App>, k: Key) {
    h.key_press(k);
    h.run();
}

fn key_with(h: &mut Harness<'static, App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run();
}

const SMALL: &str = "| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |";

/// Two words then two spaces in a cell in the middle of a row, in an existing row.
#[test]
fn spaces_typed_at_a_cells_end_stay_in_it() {
    let mut h = table_at(SMALL, 2, 7);
    type_keys(&mut h, " deux  mots");
    assert_eq!(row(&h, 2), "| 1 | 2 deux  mots | 3 |");
}

/// In a table aligned with padding (the owner's), typing after a cell's text.
#[test]
fn typing_after_a_padded_cells_text() {
    let mut h = table_at("| Pièce        | Durée |\n| ------------ | ----- |\n| Ave          | 3min  |", 2, 5);
    type_keys(&mut h, " verum");
    assert_eq!(row(&h, 2), "| Ave verum          | 3min  |");
    key(&mut h, Key::Tab);
    type_keys(&mut h, " 45s");
    assert_eq!(row(&h, 2), "| Ave verum          | 3min 45s  |");
}

/// A space first in an empty cell, then a word.
#[test]
fn a_space_first_in_an_empty_cell() {
    let mut h = table_at("| A | B |\n| --- | --- |\n|  |  |", 2, 2);
    type_keys(&mut h, " x y");
    let text = row(&h, 2);
    assert!(text == "| x y |  |" || text == "|  x y |  |", "{text}");
}

/// Enter in the last row adds a row, the caret in the same column; typing there with spaces.
#[test]
fn enter_in_the_last_row_adds_a_row() {
    let mut h = table_at(SMALL, 2, 3);
    key(&mut h, Key::Enter);
    assert_eq!(row(&h, 3), "|  |  |  |");
    assert_eq!(caret(&h).0, 3);
    type_keys(&mut h, "un deux");
    assert_eq!(row(&h, 3), "| un deux |  |  |");
    key(&mut h, Key::Tab);
    type_keys(&mut h, "trois quatre");
    key(&mut h, Key::Tab);
    type_keys(&mut h, "cinq six");
    assert_eq!(row(&h, 3), "| un deux | trois quatre | cinq six |");
}

/// Shift+Tab goes back to the cell before, at its text's end, and typing appends there.
#[test]
fn shift_tab_then_typing_appends_to_the_cell_before() {
    let mut h = table_at(SMALL, 2, 7);
    key_with(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(caret(&h), (2, 3));
    type_keys(&mut h, " a");
    assert_eq!(row(&h, 2), "| 1 a | 2 | 3 |");
}

/// Home and End stay in the caret's cell (Obsidian's cell editor).
#[test]
fn home_and_end_stay_in_the_cell() {
    let mut h = table_at("| A | B | C |\n| --- | --- | --- |\n| un | deux | trois |", 2, 9);
    key(&mut h, Key::End);
    type_keys(&mut h, "x");
    assert_eq!(row(&h, 2), "| un | deuxx | trois |", "End: the cell's end");
    key(&mut h, Key::Home);
    type_keys(&mut h, "y");
    assert_eq!(row(&h, 2), "| un | ydeuxx | trois |", "Home: the cell's start");
}

/// Left and Right step over a typed trailing space as over any character.
#[test]
fn arrows_cross_a_typed_space() {
    let mut h = table_at(SMALL, 2, 3);
    type_keys(&mut h, " ");
    key(&mut h, Key::ArrowLeft);
    type_keys(&mut h, "x");
    assert_eq!(row(&h, 2), "| 1x  | 2 | 3 |");
}

/// Backspace takes back a typed trailing space, and not the pipe.
#[test]
fn backspace_takes_a_typed_space_back() {
    let mut h = table_at(SMALL, 2, 3);
    type_keys(&mut h, "a ");
    key(&mut h, Key::Backspace);
    type_keys(&mut h, "b");
    assert_eq!(row(&h, 2), "| 1ab | 2 | 3 |");
}

/// A row with fewer cells than the table: Tab reaches the missing cells, typing fills them.
#[test]
fn a_short_row_gets_its_missing_cells() {
    let mut h = table_at("| A | B | C |\n| --- | --- | --- |\n| 1 |", 2, 3);
    key(&mut h, Key::Tab);
    type_keys(&mut h, "deux");
    assert_eq!(row(&h, 2), "| 1 | deux |  |");
}

/// Undo after typing a cell takes the typing back, the table intact.
#[test]
fn undo_after_typing_in_a_new_row() {
    let mut h = table_at(SMALL, 2, 11);
    key(&mut h, Key::Tab);
    type_keys(&mut h, "mot");
    key_with(&mut h, Modifiers::COMMAND, Key::Z);
    let doc = h.state().session.tab.doc.plain_text();
    assert!(doc.starts_with(SMALL), "{doc}");
}

/// Up and Down go to the same column in the row above and below.
#[test]
fn up_and_down_keep_the_column() {
    let mut h = table_at("| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |", 2, 7);
    key(&mut h, Key::ArrowDown);
    type_keys(&mut h, "x");
    assert_eq!(row(&h, 3), "| 4 | 5x | 6 |");
    key(&mut h, Key::ArrowUp);
    key(&mut h, Key::ArrowUp);
    type_keys(&mut h, "y");
    assert_eq!(row(&h, 0), "| A | By | C |", "the delimiter is stepped over");
}

/// A paste of several lines into a cell keeps the table (its lines joined).
#[test]
fn a_paste_of_lines_into_a_cell_keeps_the_table() {
    let mut h = table_at(SMALL, 2, 3);
    h.event(egui::Event::Paste("a\nb".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text().lines().count(), 3);
    assert_eq!(row(&h, 2), "| 1a b | 2 | 3 |");
}

/// After Insert Table, the first header cell is selected: typing replaces it, with spaces;
/// Tab goes to the next cell, its text's end.
#[test]
fn typing_over_an_inserted_tables_header() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("").unwrap());
    s.run("table.insert", &json!({"rows": 1, "columns": 2})).unwrap();
    let mut h = harness(s);
    h.run();
    type_keys(&mut h, "Nom complet");
    key(&mut h, Key::Tab);
    type_keys(&mut h, " et âge");
    assert_eq!(row(&h, 0), "| Nom complet | Column 2 et âge |");
    key(&mut h, Key::Tab);
    type_keys(&mut h, "Jean Dupont");
    assert_eq!(row(&h, 2), "| Jean Dupont |  |");
}

/// Enter in a short row's last column reaches the row under it, its missing cells added.
#[test]
fn enter_into_a_short_row_adds_its_cells() {
    let mut h = table_at("| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n| 4 |", 2, 11);
    key(&mut h, Key::Enter);
    type_keys(&mut h, "six");
    assert_eq!(row(&h, 3), "| 4 |  | six |");
}

/// Pasted lines over a selection in a cell: the table keeps its lines.
#[test]
fn a_paste_over_a_selection_in_a_cell_keeps_the_table() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text(SMALL).unwrap());
    s.run("select.set", &json!({"anchor": {"block": 2, "off": 6}, "focus": {"block": 2, "off": 7}})).unwrap();
    let mut h = harness(s);
    h.run();
    h.event(egui::Event::Paste("a\nb | c".into()));
    h.run();
    assert_eq!(row(&h, 2), "| 1 | a b \\| c | 3 |");
}

/// Typing in the last cell of a row whose cells have no space around the pipes.
#[test]
fn typing_in_a_table_without_spaces() {
    let mut h = table_at("|A|B|\n|-|-|\n|1|2|", 2, 2);
    type_keys(&mut h, " un");
    key(&mut h, Key::Tab);
    type_keys(&mut h, " deux");
    assert_eq!(row(&h, 2), "|1 un|2 deux|");
}

/// Delete at the end of a typed space deletes nothing past the cell.
#[test]
fn delete_after_a_typed_space_keeps_the_pipe() {
    let mut h = table_at(SMALL, 2, 3);
    type_keys(&mut h, " ");
    key(&mut h, Key::Delete);
    key(&mut h, Key::Delete);
    type_keys(&mut h, "z");
    let text = row(&h, 2);
    assert!(text.starts_with("| 1 z") && text.ends_with("| 2 | 3 |"), "{text}");
}
