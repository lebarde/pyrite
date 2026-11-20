//! Editing observed on Obsidian 1.15.1 (2026-11-20, docs/behavior-parity.md): a style toggled
//! at a caret, inline math, Cycle List Item, Fold More and Fold Less, a table's row or column
//! duplicated, an alias added, the properties cleared.

use super::*;

fn caret_at(s: &mut Session, block: usize, off: usize) {
    let p = json!({"block": block, "off": off});
    s.run("select.set", &json!({"anchor": p, "focus": p})).unwrap();
}

fn caret(s: &Session) -> (usize, usize) {
    assert_eq!(s.tab.sel.anchor, s.tab.sel.focus, "a caret, not a selection");
    (s.tab.sel.focus.block, s.tab.sel.focus.off)
}

#[test]
fn a_style_at_a_caret_in_a_word_wraps_the_word() {
    for (command, text, at, expected, after) in [
        ("format.bold", "a bcd e", 3, "a **bcd** e", 5),
        ("format.bold", "a bcd e", 2, "a **bcd** e", 4),
        ("format.highlight", "a bcd e", 3, "a ==bcd== e", 5),
        ("format.strikethrough", "a bcd e", 3, "a ~~bcd~~ e", 5),
        ("format.code", "a bcd e", 3, "a `bcd` e", 4),
        ("format.bold", "a été e", 4, "a **été** e", 6), // offsets in bytes: `é` takes two
        ("format.bold", "a b_c e", 3, "a **b_c** e", 5),
        ("format.bold", "l'avion", 4, "l'**avion**", 6),
        ("format.bold", "a-b-c", 3, "a-**b**-c", 7),
        // Italic inside bold: the word is wrapped once more.
        ("format.italic", "a **bcd** e", 4, "a ***bcd*** e", 5),
    ] {
        let mut s = session(text);
        caret_at(&mut s, 0, at);
        s.run(command, &json!({})).unwrap();
        assert_eq!(s.tab.doc.plain_text(), expected, "{command} at {at} in {text:?}");
        assert_eq!(caret(&s), (0, after), "{command} at {at} in {text:?}");
    }
}

#[test]
fn a_style_at_the_end_of_a_word_leaves_the_caret_after_its_closing_marker() {
    let mut s = session("a bcd e");
    caret_at(&mut s, 0, 5);
    s.run("format.bold", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a **bcd** e");
    assert_eq!(caret(&s), (0, 9));
}

#[test]
fn a_style_at_a_caret_away_from_words_writes_its_markers_around_the_caret() {
    for (text, at, expected) in [("a  b", 2, "a **** b"), ("", 0, "****"), ("a bc, e", 5, "a bc,**** e")] {
        let mut s = session(text);
        caret_at(&mut s, 0, at);
        s.run("format.bold", &json!({})).unwrap();
        assert_eq!(s.tab.doc.plain_text(), expected, "at {at} in {text:?}");
        assert_eq!(caret(&s), (0, at + 2));
    }
}

#[test]
fn a_style_at_a_caret_inside_formatted_text_comes_off() {
    for (command, text, at, expected, after) in [
        ("format.bold", "a **bcd** e", 5, "a bcd e", 3),
        ("format.bold", "a **bcd fgh** e", 5, "a bcd fgh e", 3),
        ("format.italic", "a *bcd* e", 4, "a bcd e", 3),
        ("format.highlight", "a ==bcd== e", 5, "a bcd e", 3),
        ("format.code", "a `bcd` e", 4, "a bcd e", 3),
    ] {
        let mut s = session(text);
        caret_at(&mut s, 0, at);
        s.run(command, &json!({})).unwrap();
        assert_eq!(s.tab.doc.plain_text(), expected, "{command} at {at} in {text:?}");
        assert_eq!(caret(&s), (0, after), "{command} at {at} in {text:?}");
    }
}

#[test]
fn a_style_at_the_end_of_formatted_text_steps_over_its_closing_marker() {
    for (command, text, at, after) in [("format.bold", "a **bcd** e", 7, 9), ("format.code", "a `bcd` e", 6, 7)] {
        let mut s = session(text);
        caret_at(&mut s, 0, at);
        s.run(command, &json!({})).unwrap();
        assert_eq!(s.tab.doc.plain_text(), text, "{command}: the note doesn't change");
        assert_eq!(caret(&s), (0, after), "{command} at {at} in {text:?}");
    }
}

#[test]
fn a_style_turned_on_or_off_on_purpose_at_a_caret_does_only_that() {
    let mut s = session("a **bcd** e");
    caret_at(&mut s, 0, 5);
    s.run("format.bold", &json!({"value": true})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a **bcd** e", "already bold");
    let mut s = session("a bcd e");
    caret_at(&mut s, 0, 3);
    assert!(s.run("format.bold", &json!({"value": false})).is_err(), "nothing to take off");
    assert_eq!(s.tab.doc.plain_text(), "a bcd e");
}

#[test]
fn inline_math_wraps_the_selection_or_the_word_in_dollars_and_comes_off() {
    let mut s = session("a bcd e");
    s.run("select.text", &json!({"text": "bcd"})).unwrap();
    s.run("format.inlineMath", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a $bcd$ e");
    let mut s = session("a bcd e");
    caret_at(&mut s, 0, 2);
    s.run("format.inlineMath", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a $bcd$ e");
    assert_eq!(caret(&s), (0, 3));
    s.run("format.inlineMath", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a bcd e");
    assert_eq!(caret(&s), (0, 2));
}

#[test]
fn cycle_list_item_goes_from_a_line_to_a_list_item_a_to_do_a_done_one_and_back() {
    let mut s = session("hello");
    caret_at(&mut s, 0, 2);
    let mut seen = Vec::new();
    for _ in 0..4 {
        s.run("format.cycleList", &json!({})).unwrap();
        seen.push((s.tab.doc.plain_text(), caret(&s).1));
    }
    let expected = [("- hello", 4), ("- [ ] hello", 8), ("- [x] hello", 8), ("- hello", 4)];
    assert_eq!(seen, expected.map(|(t, c)| (t.to_string(), c)));
}

#[test]
fn cycle_list_item_keeps_a_numbered_items_number_and_an_indent() {
    for (text, at, expected, after) in [("1. hello", 5, "1. [ ] hello", 9), ("  - hello", 6, "  - [ ] hello", 10)] {
        let mut s = session(text);
        caret_at(&mut s, 0, at);
        s.run("format.cycleList", &json!({})).unwrap();
        assert_eq!(s.tab.doc.plain_text(), expected);
        assert_eq!(caret(&s), (0, after));
    }
}

#[test]
fn cycle_list_item_gives_every_selected_line_the_first_lines_step() {
    let mut s = session("one\n- two");
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 1, "off": 3}})).unwrap();
    s.run("format.cycleList", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- one\n- two", "the list item stays one");
    assert_eq!(kinds(&s), vec![BlockKind::ListBullet, BlockKind::ListBullet]);
    s.run("format.cycleList", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- [ ] one\n- [ ] two");
}

#[test]
fn cycle_list_item_is_one_undo_step() {
    let mut s = session("hello");
    s.run("format.cycleList", &json!({})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "hello");
}

fn folded(s: &Session) -> Vec<usize> {
    s.tab.doc.blocks.iter().enumerate().filter(|(_, b)| b.folded).map(|(i, _)| i).collect()
}

#[test]
fn fold_more_folds_one_more_level_around_the_caret_and_fold_less_undoes_it_outside_in() {
    let mut s = session("# A\na\n## B\nb\n### C\nc\n## D\nd\n# E\ne");
    caret_at(&mut s, 5, 0);
    s.run("format.foldMore", &json!({})).unwrap();
    assert_eq!(folded(&s), vec![4], "C first");
    s.run("format.foldMore", &json!({})).unwrap();
    assert_eq!(folded(&s), vec![2, 4], "then B");
    s.run("format.foldMore", &json!({})).unwrap();
    assert_eq!(folded(&s), vec![0, 2, 4], "then A");
    assert!(s.run("format.foldMore", &json!({})).is_err(), "nothing left to fold around the caret");
    s.run("format.foldLess", &json!({})).unwrap();
    assert_eq!(folded(&s), vec![2, 4], "A opens first");
    s.run("format.foldLess", &json!({})).unwrap();
    s.run("format.foldLess", &json!({})).unwrap();
    assert_eq!(folded(&s), Vec::<usize>::new());
    assert!(s.run("format.foldLess", &json!({})).is_err());
}

#[test]
fn fold_more_takes_the_list_items_before_the_headings() {
    let mut s = session("# A\n- one\n  - two\n    - three\n  - four");
    caret_at(&mut s, 2, 0);
    s.run("format.foldMore", &json!({})).unwrap();
    assert_eq!(folded(&s), vec![2], "the caret's item, which has one under it");
    s.run("format.foldMore", &json!({})).unwrap();
    assert_eq!(folded(&s), vec![1, 2], "the item it is nested in");
    s.run("format.foldMore", &json!({})).unwrap();
    assert_eq!(folded(&s), vec![0, 1, 2], "then the heading");
}

/// A session on a note read as Markdown, its frontmatter parsed.
fn note(text: &str) -> Session {
    Session::new(pyrite_formats::read(pyrite_formats::Format::Markdown, text.as_bytes()).unwrap())
}

const TABLE: &str = "| a | b |\n| :- | -: |\n| 1 | 2 |\n| 3 | 4 |";

#[test]
fn duplicate_row_puts_a_copy_under_the_caret_s_row_with_the_caret_in_it() {
    let mut s = session(TABLE);
    caret_at(&mut s, 2, 2);
    s.run("table.duplicateRow", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "| a | b |\n| :- | -: |\n| 1 | 2 |\n| 1 | 2 |\n| 3 | 4 |");
    assert_eq!(caret(&s), (3, 2));
    caret_at(&mut s, 0, 2);
    assert!(s.run("table.duplicateRow", &json!({})).is_err(), "the header has no copy");
}

#[test]
fn duplicate_column_puts_a_copy_on_the_right_with_its_alignment() {
    let mut s = session(TABLE);
    caret_at(&mut s, 2, 2);
    s.run("table.duplicateColumn", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "| a | a | b |\n| :- | :- | -: |\n| 1 | 1 | 2 |\n| 3 | 3 | 4 |");
    assert_eq!(caret(&s), (2, 6), "in the copy, as far into it");
}

#[test]
fn add_alias_makes_an_empty_aliases_property_or_adds_the_one_given() {
    let mut s = session("hello");
    s.run("props.addAlias", &json!({})).unwrap();
    assert_eq!(s.tab.doc.frontmatter.get("aliases"), Some(&pyrite_model::PropValue::List(vec![])));
    let written =
        String::from_utf8(pyrite_formats::write(pyrite_formats::Format::Markdown, &s.tab.doc).unwrap()).unwrap();
    // Obsidian writes `aliases:` with nothing after it; Pyrite writes every empty list as `[]`.
    assert_eq!(written, "---\naliases: []\n---\nhello\n");
    s.run("props.addAlias", &json!({"alias": "Bonjour"})).unwrap();
    s.run("props.addAlias", &json!({"alias": "Bonjour"})).unwrap();
    let r = s.run("props.addAlias", &json!({"alias": "Salut"})).unwrap();
    assert_eq!(r["value"], json!(["Bonjour", "Salut"]), "an alias once");
    let mut s = note("---\ntags: a\n---\nhello");
    let r = s.run("props.addAlias", &json!({})).unwrap();
    assert_eq!(r["changed"], json!(true));
    assert!(s.tab.doc.frontmatter.contains_key("tags"), "the other properties stay");
}

#[test]
fn clear_properties_takes_the_whole_frontmatter_away_and_undo_brings_it_back() {
    let mut s = note("---\ntags: a\nx: 1\n---\nhello");
    s.run("props.clear", &json!({})).unwrap();
    assert!(s.tab.doc.frontmatter.is_empty());
    assert_eq!(pyrite_formats::frontmatter_source(&s.tab.doc), "");
    assert!(s.run("props.clear", &json!({})).is_err(), "nothing left to clear");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(pyrite_formats::frontmatter_source(&s.tab.doc), "tags: a\nx: 1");
}

/// Fold Properties (1.15.1): the note's properties show their heading only, in that tab; the
/// note doesn't change; a note without properties has nothing to fold.
#[test]
fn the_properties_fold_in_their_tab() {
    let mut s = note("---\ntags: a\n---\nhello");
    let id = s.tab_id();
    let r = s.run("props.toggleFold", &json!({})).unwrap();
    assert_eq!(r["folded"], json!(true));
    assert!(s.props_folded(id) && !s.tab.dirty && !s.can_undo());
    s.run("workspace.newTab", &json!({})).unwrap();
    assert!(!s.props_folded(s.tab_id()) && s.props_folded(id), "the other tab keeps its own");
    assert!(s.run("props.toggleFold", &json!({})).is_err(), "no properties here");
    let mut s = note("---\ntags: a\n---\nhello");
    s.run("props.toggleFold", &json!({"value": true})).unwrap();
    s.run("props.toggleFold", &json!({"value": true})).unwrap();
    assert!(s.tab.props_folded);
}
