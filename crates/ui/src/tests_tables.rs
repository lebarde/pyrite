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

fn shown_caret(h: &Harness<'static, App>) -> Option<egui::Pos2> {
    let st = h.state();
    st.editor.caret_on_screen(&st.session.tab.doc, st.session.tab.sel.focus).map(|r| r.center())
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
    type_keys(&mut h, "3min45s");
    assert_eq!(row(&h, 2), "| Ave verum          | 3min45s  |", "Tab selected the cell's text: typing replaced it");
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

/// Shift+Tab goes back to the cell before, its text selected (owner's request, 2026-12-02):
/// typing replaces it; End then types after it.
#[test]
fn shift_tab_selects_the_cell_before() {
    let mut h = table_at("| A | B | C |\n| --- | --- | --- |\n| un | 2 | 3 |", 2, 8);
    key_with(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(h.state().session.selected_text(), "un");
    type_keys(&mut h, "un mot");
    assert_eq!(row(&h, 2), "| un mot | 2 | 3 |");
    key(&mut h, Key::Tab);
    key(&mut h, Key::End);
    type_keys(&mut h, " et");
    assert_eq!(row(&h, 2), "| un mot | 2 et | 3 |");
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
/// Tab selects the next cell's text, which typing replaces too (owner's request, 2026-12-02).
#[test]
fn typing_over_an_inserted_tables_header() {
    let mut s = Session::new(pyrite_engine::model::Document::from_text("").unwrap());
    s.run("table.insert", &json!({"rows": 1, "columns": 2})).unwrap();
    let mut h = harness(s);
    h.run();
    type_keys(&mut h, "Nom complet");
    key(&mut h, Key::Tab);
    type_keys(&mut h, "Âge en ans");
    assert_eq!(row(&h, 0), "| Nom complet | Âge en ans |");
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
    type_keys(&mut h, "deux");
    assert_eq!(row(&h, 2), "|1 un|deux|");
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

/// The arrows move a caret at a line's end, whatever the line ends with and whatever is around
/// it (owner's bug, 2026-12-02: "dans certaines conditions" the caret stayed; the case wasn't
/// found among these, but a table's last cell was one: Right stayed there). The caret moves on
/// screen, not only in the source (hidden syntax could swallow a step).
#[test]
fn the_arrows_move_a_caret_at_a_lines_end() {
    let lines = [
        "texte simple",
        "du **gras**",
        "un [[lien]]",
        "un [lien](https://x.fr)",
        "un %%commentaire%%",
        "du `code`",
        "des maths $x^2$",
        "un #tag",
        "- élément",
        "- [ ] tâche",
        "# Titre",
        "> citation",
        "a | b",
        "https://x.fr",
        "==surligné==",
        "![[image.png]]",
        "texte ^bloc",
        "note[^1]",
        "<b>html</b>",
        "texte  ",
        "été 🎵",
        "قبل النص",
        "> [!note] Titre",
        "*italique*",
        "~~barré~~",
        "1. numéro",
        "    - sous-élément",
        "",
        "une ligne très longue qui va devoir se replier sur plusieurs lignes à l'écran parce qu'elle dépasse largement la largeur de la fenêtre de neuf cents pixels que le harnais utilise pour les tests",
    ];
    let contexts: [(&str, &str); 4] = [
        ("avant\n", "\naprès"),
        ("| A | B |\n| --- | --- |\n| 1 | 2 |\n", "\naprès"),
        ("avant\n", "\n| A | B |\n| --- | --- |\n| 1 | 2 |"),
        ("avant\n", ""),
    ];
    let mut stuck = Vec::new();
    for (ci, (pre, post)) in contexts.iter().enumerate() {
        for line in lines {
            let text = format!("{pre}{line}{post}");
            let block = pre.matches('\n').count();
            for k in [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown] {
                let mut h = table_at(&text, block, line.len());
                let before = shown_caret(&h);
                key(&mut h, k);
                h.run();
                let after = shown_caret(&h);
                let can = match k {
                    Key::ArrowRight | Key::ArrowDown => !post.is_empty(),
                    _ => true,
                };
                // A right-to-left line: Left goes on, and there is nothing after the note's end.
                let rtl_at_end = line.starts_with('ق') && post.is_empty() && k == Key::ArrowLeft;
                if can && after == before && !rtl_at_end {
                    stuck.push(format!("ctx{ci} {line:?} {k:?} at {before:?}"));
                }
            }
        }
    }
    assert!(stuck.is_empty(), "{}", stuck.join("\n"));
}

/// The same after something was typed at the line's end (a suggestion opened by it, a pair).
#[test]
fn the_arrows_move_after_typing_at_a_lines_end() {
    let typed =
        ["x", "#ta", "[[A", "/", "/code", ":", "@", "$", "**", "a ", "- ", "[", "(", "`", "==", "%%", "#", "> "];
    let mut stuck = Vec::new();
    for t in typed {
        for k in [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown] {
            let mut h = table_at("avant\nligne\naprès", 1, 5);
            type_keys(&mut h, t);
            let before = shown_caret(&h);
            key(&mut h, k);
            h.run();
            let after = shown_caret(&h);
            if after == before {
                stuck.push(format!("{t:?} {k:?} at {before:?} suggest={}", h.state().suggest.is_open()));
            }
        }
    }
    assert!(stuck.is_empty(), "{}", stuck.join("\n"));
}

/// The same next to blocks shown otherwise (code, formulas, embeds, callouts, properties), in
/// Live Preview and Source mode.
#[test]
fn the_arrows_move_next_to_blocks() {
    let blocks = [
        "```\ncode\n```",
        "$$\nx^2\n$$",
        "![[image.png]]",
        "---",
        "> [!note]\n> corps",
        "```mermaid\ngraph TD\nA-->B\n```",
        "%%\ncommentaire\n%%",
        "[^1]: note",
        "",
        "\n",
        "- a\n- b",
        "# Titre",
        "<div>\nhtml\n</div>",
        "***",
        "- [x] fait",
    ];
    let mut stuck = Vec::new();
    for b in blocks {
        // the block after the line, then before it; and the note starting with properties
        for (text, block) in [
            (format!("avant\nligne\n{b}\naprès"), 1usize),
            (format!("avant\n{b}\nligne\naprès"), 2 + b.matches('\n').count()),
            (format!("---\ntitre: x\n---\nligne\n{b}\naprès"), 3),
        ] {
            for k in [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown] {
                for mode in ["livePreview", "source"] {
                    let mut h = table_at(&text, block, 5);
                    h.state_mut().session.run("workspace.setViewMode", &json!({"mode": mode})).unwrap();
                    h.run();
                    let before = (caret(&h), shown_caret(&h));
                    key(&mut h, k);
                    h.run();
                    let after = (caret(&h), shown_caret(&h));
                    if after.0 == before.0 || after.1 == before.1 {
                        stuck.push(format!("{mode} {text:?} {k:?} {before:?} -> {after:?}"));
                    }
                }
            }
        }
    }
    assert!(stuck.is_empty(), "{}", stuck.join("\n"));
}

/// Left and Right at a table's edges leave it (the caret stayed in the last cell); inside it,
/// they step over the pipes without selecting (Tab selects).
#[test]
fn the_arrows_leave_a_table_at_its_edges() {
    let text = "avant\n| A | B |\n| --- | --- |\n| 1 | 2 |\naprès";
    let mut h = table_at(text, 3, 7);
    key(&mut h, Key::ArrowRight);
    assert_eq!(caret(&h), (4, 0), "out of the last cell, to the line after");
    let mut h = table_at(text, 1, 2);
    key(&mut h, Key::ArrowLeft);
    assert_eq!(caret(&h), (0, 5), "out of the first cell, to the line before");
    let mut h = table_at(text, 3, 6);
    key(&mut h, Key::ArrowLeft);
    assert_eq!(caret(&h), (3, 3), "the cell before's end");
    assert!(h.state().session.tab.sel.is_collapsed(), "nothing selected");
    let mut h = table_at("| A | B |\n| --- | --- |\n| 1 | 2 |", 2, 7);
    key(&mut h, Key::ArrowRight);
    assert_eq!(caret(&h), (2, 7), "the note's end: the caret stays");
}
