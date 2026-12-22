//! Text and windows that go from right to left.

use super::*;

/// A Hebrew line reads from the right: its first letter's caret is at the right, the end at
/// the left; a click left of its text puts the caret at its end; Arabic's too (owner's
/// request, 2026-11-20: right-to-left languages).
#[test]
fn a_right_to_left_line_shows_and_takes_clicks_from_the_right() {
    let doc = pyrite_engine::model::Document::from_text("שלום עולם\nسلام عليكم\nabc").unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "source"})).unwrap();
    let mut h = harness(s);
    h.run();
    let (ed, doc) = (&h.state().editor, &h.state().session.tab.doc);
    let he = |off: usize| ed.x_of(doc, 0, off).unwrap();
    let n = "שלום עולם".len();
    assert!(he(0) > he("ש".len()) && he("שלום ".len()) < he("שלום".len()) && he(n) < he(0), "from the right");
    let latin = ed.x_of(doc, 2, 0).unwrap();
    assert!(he(n) > latin + 100.0, "the line's end is far right of a Latin line's start: {} {latin}", he(n));
    let ar = |off: usize| ed.x_of(doc, 1, off).unwrap();
    assert!(ar(0) > ar("سلام".len()) && ar("سلام".len()) > ar("سلام عليكم".len()));
    // A click just right of the Hebrew line's last letter (its left end) puts the caret at
    // the end of the line.
    let y = h.state().editor.point_of(doc, pyrite_engine::model::Pos::new(0, n)).map(|p| p.y).unwrap();
    let x = he(n) + 1.0;
    click(&mut h, egui::pos2(x, y));
    assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(0, n));
}

#[test]
fn a_line_after_a_right_to_left_one_turns_its_box_but_code_and_tables_have_their_own_way() {
    // Obsidian 1.15.1: digits after a Hebrew line go right to left, a quote's bar and a list's
    // bullet on the right; a code block left to right; a table the way of its first cell.
    let text = "abc\n> 678\nשלום\n> 123\n- 45\n```\nא\n```\n| א | ב |\n|---|---|\n| 1 | 2 |";
    let doc = pyrite_engine::model::Document::from_text(text).unwrap();
    let mut h = harness(Session::new(doc));
    h.run();
    let (ed, doc) = (&h.state().editor, &h.state().session.tab.doc);
    let latin = ed.x_of(doc, 0, 0).unwrap();
    let (ltr_quote, _, _) = ed.text_band_of(1).unwrap();
    let (rtl_quote, _, _) = ed.text_band_of(3).unwrap();
    assert!(rtl_quote.left() < ltr_quote.left() && rtl_quote.right() < ltr_quote.right(), "the bar on the right");
    let bullet = ed.bullets_of(4).first().copied().unwrap();
    assert!(bullet.x > latin + 200.0, "the bullet on the right: {bullet:?}");
    assert!(ed.x_of(doc, 6, 0).unwrap() < latin + 50.0, "code from the left");
    let (head, _) = ed.table_cells(8).expect("the header");
    assert!(head.len() == 2 && head[0].left() > head[1].left(), "the first column at the right: {head:?}");
}

/// #34: a column marked `:--` sets a right-to-left cell at its left (HTML's `text-align:
/// left`); unmarked, `---`, the cell starts where its text does, at its right.
#[test]
fn a_left_aligned_column_keeps_a_right_to_left_cell_at_its_left() {
    let start_of_cell = |delimiter: &str| {
        let text = format!("| שלום עולם רב | x |\n|{delimiter}|---|\n| א | ב |");
        let doc = pyrite_engine::model::Document::from_text(&text).unwrap();
        let mut h = harness(Session::new(doc));
        h.run();
        let (ed, doc) = (&h.state().editor, &h.state().session.tab.doc);
        let (cells, _) = ed.table_cells(2).expect("the body row");
        let column = cells.iter().max_by(|a, b| a.left().total_cmp(&b.left())).copied().unwrap();
        // The cell's letter: its x against its column (the table goes right to left: the
        // first column is the one at the right).
        let x = ed.x_of(doc, 2, 2).unwrap();
        (x - column.left(), column.right() - x)
    };
    let (from_left, _) = start_of_cell(":--");
    assert!(from_left < 30.0, ":-- at the left: {from_left}");
    let (_, from_right) = start_of_cell("---");
    assert!(from_right < 30.0, "--- at the right: {from_right}");
}

#[test]
fn a_right_to_left_language_turns_the_window() {
    // Obsidian 1.15.1 in Arabic: the left panel and the ribbon on the right, the tabs from the
    // right, the note's lines still their own way.
    let shown = |lang: pyrite_i18n::Lang| {
        pyrite_i18n::set_language(lang);
        let doc = pyrite_engine::model::Document::from_text("abc").unwrap();
        let mut h = harness(Session::new(doc));
        h.run();
        let graph = h.get_by_label(pyrite_i18n::tr("Open Graph")).rect().center().x;
        let tab = h.get_by_label(pyrite_i18n::tr("Untitled")).rect().center().x;
        let (ed, doc) = (&h.state().editor, &h.state().session.tab.doc);
        let text = ed.x_of(doc, 0, 0).unwrap();
        pyrite_i18n::set_language(pyrite_i18n::Lang::En);
        (graph, tab, text)
    };
    let (graph, tab, text) = shown(pyrite_i18n::Lang::En);
    assert!(graph < 100.0 && tab < 450.0, "left to right: {graph} {tab}");
    let (graph_ar, tab_ar, text_ar) = shown(pyrite_i18n::Lang::Ar);
    assert!(graph_ar > 800.0, "the ribbon at the right: {graph_ar}");
    assert!(tab_ar > 450.0, "the tabs from the right: {tab_ar}");
    assert!(text_ar < tab_ar && (text_ar - text).abs() < 450.0, "a Latin line still from its left: {text_ar}");
}

#[test]
fn a_right_to_left_field_moves_its_caret_and_takes_clicks_the_way_it_shows() {
    let doc = pyrite_engine::model::Document::from_text("abc").unwrap();
    let mut h = harness(Session::new(doc));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("אבג");
    h.run();
    let caret = |h: &Harness<'static, App>| {
        let id = h.ctx.memory(|m| m.focused()).expect("the palette's field has the focus");
        let state = egui::text_edit::TextEditState::load(&h.ctx, id).expect("a text field");
        state.cursor.char_range().expect("a caret").primary.index.0
    };
    assert_eq!(caret(&h), 3);
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(caret(&h), 2, "Right goes back in the text, as it goes right on screen");
    // The text goes from the right: a click left of it puts the caret at its end.
    let field = h.get_by_role(egui::accesskit::Role::TextInput).rect();
    click(&mut h, egui::pos2(field.left() + 3.0, field.center().y));
    h.run();
    assert_eq!(caret(&h), 3, "the end of the text is at its left");
}

/// A faded text (a pane without the focus, a disabled button) is a copy egui makes anew at each
/// frame: a right-to-left one is not laid out again for it, and the window rests.
#[test]
fn a_faded_right_to_left_text_lets_the_window_rest() {
    let (dir, mut s) = note_in_two_panes();
    s.run("app.setLanguage", &json!({"language": "ar"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(620.0, 800.0)).build_ui_state(frame, App::new(s));
    h.run_steps(30);
    let rests = super::transition::at_rest(&h);
    h.state_mut().run("app.setLanguage", json!({"language": "en"}));
    assert!(rests, "{:?}", h.ctx.repaint_causes());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A note with a property, in two panes.
fn note_in_two_panes() -> (std::path::PathBuf, Session) {
    let dir = fresh_dir("rtl-panes");
    std::fs::write(dir.join("A.md"), "---\ntags: [a]\n---\ntext\n").unwrap();
    let mut s = Session::new(sample_document());
    s.run("vault.open", &json!({"path": dir})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("workspace.splitVertical", &json!({})).unwrap();
    (dir, s)
}
