//! Formatting observed on Obsidian 1.15.1 (2026-11-20, docs/behavior-parity.md): a style
//! toggled at a caret, inline math, Cycle List Item, Fold More and Fold Less.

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
