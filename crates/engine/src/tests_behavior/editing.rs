//! Editing a note: typing, Enter and Backspace, the caret and word moves, the selection,
//! formatting (bold, headings, lists, tasks, code blocks, folds), find and replace, the
//! clipboard, and lines a note renders (callouts, footnotes).

use super::*;
use pyrite_model::Pos;

#[test]
fn enter_at_the_end_of_a_heading_starts_a_normal_paragraph() {
    let mut s = session("Title");
    s.run("format.heading", &json!({"level": 1})).unwrap();
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading1, BlockKind::Normal]);
}

#[test]
fn enter_inside_a_heading_splits_it_into_two_headings() {
    let mut s = session("Big Title");
    s.run("format.heading", &json!({"level": 1})).unwrap();
    s.run("select.text", &json!({"text": " Title"})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading1, BlockKind::Heading1]);
}

#[test]
fn backspace_at_the_start_of_a_paragraph_joins_it_to_the_previous_one() {
    let mut s = session("one\ntwo");
    s.run("caret.lineStart", &json!({})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "onetwo");
}

#[test]
fn typing_over_a_selection_replaces_it_and_undo_brings_it_back_selected() {
    let mut s = session("hello world");
    s.run("select.text", &json!({"text": "world"})).unwrap();
    s.run("text.insert", &json!({"text": "there"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "hello there");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "hello world");
    assert_eq!(s.selected_text(), "world");
}

#[test]
fn left_with_a_selection_collapses_to_its_start() {
    let mut s = session("abc");
    s.run("select.all", &json!({})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, s.tab.doc.start());
}

#[test]
fn bold_wraps_the_selection_with_markdown_markers() {
    let mut s = session("hello world");
    s.run("select.text", &json!({"text": "world"})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "hello **world**");
    // Obsidian keeps the selection on the content, its markers included.
    assert_eq!(s.selected_text(), "**world**");
}

#[test]
fn bold_again_removes_the_markers_and_keeps_the_selection() {
    let mut s = session("hello world");
    s.run("select.text", &json!({"text": "world"})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "hello world");
    assert_eq!(s.selected_text(), "world");
}

#[test]
fn heading_with_select_all_changes_every_paragraph() {
    let mut s = session("one\ntwo\nthree");
    s.run("select.all", &json!({})).unwrap();
    s.run("format.heading", &json!({"level": 1})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading1; 3]);
}

#[test]
fn bullet_list_adds_the_markdown_prefix_and_keeps_the_selection() {
    let mut s = session("one\ntwo\nthree");
    s.run("select.all", &json!({})).unwrap();
    s.run("format.bulletList", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- one\n- two\n- three");
    // Obsidian: Select All + Bulleted List keeps the entire list selected, prefixes included.
    assert_eq!(s.selected_text(), "- one\n- two\n- three");
}

#[test]
fn bullet_list_toggles_off_on_a_uniform_bulleted_list() {
    let mut s = session("- one\n- two");
    s.run("select.all", &json!({})).unwrap();
    s.run("format.bulletList", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one\ntwo");
    assert_eq!(s.selected_text(), "one\ntwo");
}

#[test]
fn a_partial_selection_inside_a_list_item_prefixes_the_whole_paragraph() {
    let mut s = session("hello world\nsecond line");
    s.run("select.text", &json!({"text": "world"})).unwrap();
    s.run("format.bulletList", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- hello world\nsecond line");
    assert_eq!(s.selected_text(), "world");
}

#[test]
fn numbered_list_and_blockquote_apply_to_every_paragraph_touched() {
    let mut s = session("one\ntwo\nthree");
    s.run("select.all", &json!({})).unwrap();
    s.run("format.numberedList", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "1. one\n1. two\n1. three");
    s.run("select.all", &json!({})).unwrap();
    s.run("format.blockquote", &json!({})).unwrap();
    // The Markdown prefix of the previous kind is replaced, not stacked.
    assert_eq!(s.tab.doc.plain_text(), "> one\n> two\n> three");
}

#[test]
fn task_list_creates_uncheked_items_and_toggle_flips_the_checkbox() {
    let mut s = session("wash the dishes\nwater the plants");
    s.run("select.all", &json!({})).unwrap();
    s.run("format.taskList", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- [ ] wash the dishes\n- [ ] water the plants");
    s.run("select.all", &json!({})).unwrap();
    s.run("format.toggleTask", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- [x] wash the dishes\n- [x] water the plants");
    s.run("format.toggleTask", &json!({"value": false})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- [ ] wash the dishes\n- [ ] water the plants");
}

#[test]
fn code_block_wraps_the_selection_in_a_markdown_fence() {
    let mut s = session("intro\nfn main() {}");
    s.run("select.text", &json!({"text": "fn main() {}"})).unwrap();
    s.run("format.codeBlock", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "intro\n```\nfn main() {}\n```");
    // The selection covers the code content; the fences are outside it.
    assert_eq!(s.selected_text(), "fn main() {}");
    // Toggle off removes the fences that delimit the range and returns to a plain paragraph.
    s.run("format.codeBlock", &json!({"value": false})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "intro\nfn main() {}");
}

#[test]
fn toggle_fold_and_fold_all_unfold_all() {
    let mut s = session("# Heading 1\ncontent 1\n## Subheading\ncontent 2");

    // Caret inside content 1 folds preceding heading (Heading 1)
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 2}})).unwrap();
    s.run("format.toggleFold", &json!({})).unwrap();
    assert!(s.tab.doc.block(0).unwrap().folded);
    assert!(!s.tab.doc.block(2).unwrap().folded);

    // Toggle again unfolds
    s.run("format.toggleFold", &json!({})).unwrap();
    assert!(!s.tab.doc.block(0).unwrap().folded);

    // Fold all folds all headings
    s.run("format.foldAll", &json!({})).unwrap();
    assert!(s.tab.doc.block(0).unwrap().folded);
    assert!(s.tab.doc.block(2).unwrap().folded);

    // Unfold all unfolds all headings
    s.run("format.unfoldAll", &json!({})).unwrap();
    assert!(!s.tab.doc.block(0).unwrap().folded);
    assert!(!s.tab.doc.block(2).unwrap().folded);
}

#[test]
fn insert_markdown_link_wraps_or_inserts_markdown_link() {
    let mut s = session("Check this reference today");
    // Select "reference"
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 11}, "focus": {"block": 0, "off": 20}})).unwrap();
    s.run("link.insertMarkdownLink", &json!({"url": "https://example.com"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "Check this [reference](https://example.com) today");

    // With explicit text and no selection
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}})).unwrap();
    s.run("link.insertMarkdownLink", &json!({"url": "https://rust-lang.org", "text": "Rust"})).unwrap();
    assert_eq!(
        s.tab.doc.plain_text(),
        "[Rust](https://rust-lang.org)Check this [reference](https://example.com) today"
    );
}

#[test]
fn insert_embed_formats_as_transclusion_wikilink() {
    let mut s = session("Embed here: ");
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 12}})).unwrap();
    s.run("link.insertEmbed", &json!({"target": "Diagram.png"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "Embed here: ![[Diagram.png]]");

    // Embed heading
    s.run("link.insertEmbed", &json!({"target": "Note A", "heading": "Section 1"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "Embed here: ![[Diagram.png]]![[Note A#Section 1]]");
}

#[test]
fn frontmatter_property_and_tag_manipulation() {
    let mut s = session("Note content");
    assert!(s.tab.doc.frontmatter.is_empty());

    // 1. Add property
    s.run("props.addProperty", &json!({"key": "status", "value": "draft"})).unwrap();
    assert_eq!(s.tab.doc.property("status").as_deref(), Some("draft"));

    // 2. Edit property
    s.run("props.editProperty", &json!({"key": "status", "value": "published"})).unwrap();
    assert_eq!(s.tab.doc.property("status").as_deref(), Some("published"));

    // 3. Add tag
    s.run("props.addTag", &json!({"tag": "#research"})).unwrap();
    assert_eq!(s.tab.doc.property("tags").as_deref(), Some("research"));
    s.run("props.addTag", &json!({"tag": "project"})).unwrap();
    assert_eq!(s.tab.doc.property("tags").as_deref(), Some("research, project"));

    // 4. Remove property
    s.run("props.removeProperty", &json!({"key": "status"})).unwrap();
    assert!(!s.tab.doc.frontmatter.contains_key("status"));
}

/// Regression (review of 2026-10-23): without case, `find.find` searched the lowercased line
/// and reported its offsets, wrong after a character whose lowercase is longer (`İ`, 2 bytes,
/// lowercases to 3): `abc` was found at 10 instead of 7, and the selection missed it.
#[test]
fn find_without_case_reports_offsets_in_the_line() {
    let mut s = session("İİİ abc\nnothing\nX ÉTÉ x été");
    let res = s.run("find.find", &json!({"query": "abc"})).unwrap();
    assert_eq!(res["matches"][0]["off"], json!(7));
    assert_eq!(res["matches"][0]["len"], json!(3));
    // The caret stays (the owner's request, 2026-11-12): F3 goes to the match.
    assert_eq!(s.selected_text(), "");
    s.run("search.next", &json!({})).unwrap();
    assert_eq!(s.selected_text(), "abc");
    // Accents and case: every way it is written, at its own offsets.
    let res = s.run("find.find", &json!({"query": "été"})).unwrap();
    let found: Vec<(u64, u64)> = res["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["off"].as_u64().unwrap(), m["len"].as_u64().unwrap()))
        .collect();
    assert_eq!(found, vec![(2, 5), (10, 5)]);
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}})).unwrap();
    s.run("search.next", &json!({})).unwrap();
    assert_eq!(s.selected_text(), "ÉTÉ");
    let res = s.run("find.find", &json!({"query": "x", "caseSensitive": true})).unwrap();
    assert_eq!(res["count"], json!(1));
}

#[test]
fn search_and_replace_in_file_and_quick_switcher() {
    let mut s = session("Alpha Beta Gamma\nAlpha Delta Epsilon");

    // 1. Find in file
    let res = s.run("find.find", &json!({"query": "Delta"})).unwrap();
    assert_eq!(res.get("count").and_then(serde_json::Value::as_u64), Some(1));
    s.run("search.next", &json!({})).unwrap();
    assert_eq!(s.selected_text(), "Delta");

    // 2. Replace single occurrence
    let rep = s.run("find.replace", &json!({"find": "Alpha", "replace": "Omega", "all": false})).unwrap();
    assert_eq!(rep.get("replaced").and_then(serde_json::Value::as_u64), Some(1));
    assert_eq!(s.tab.doc.plain_text(), "Omega Beta Gamma\nAlpha Delta Epsilon");

    // 3. Replace all occurrences
    let rep_all = s.run("find.replace", &json!({"find": "Alpha", "replace": "Zeta", "all": true})).unwrap();
    assert_eq!(rep_all.get("replaced").and_then(serde_json::Value::as_u64), Some(1));
    assert_eq!(s.tab.doc.plain_text(), "Omega Beta Gamma\nZeta Delta Epsilon");

    // 4. Search tags and Quick Switcher
    s.graph.tags.entry("rust".into()).or_default().insert(pyrite_model::VaultPath::new("Rust Note.md").unwrap());
    s.graph.outgoing.insert(pyrite_model::VaultPath::new("Rust Note.md").unwrap(), Vec::new());
    s.graph.outgoing.insert(pyrite_model::VaultPath::new("Guide.md").unwrap(), Vec::new());

    let tags = s.run("search.tags", &json!({"tag": "rust"})).unwrap();
    assert_eq!(tags.get("count").and_then(serde_json::Value::as_u64), Some(1));

    let qs = s.run("nav.quickSwitcher", &json!({"query": "rust"})).unwrap();
    assert_eq!(qs.get("count").and_then(serde_json::Value::as_u64), Some(1));
}

#[test]
fn typing_markdown_at_a_line_start_changes_its_kind() {
    let mut s = session("");
    s.run("text.insert", &json!({"text": "## Plan"})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading2]);
    // Home goes to the title's first word, then, again, to the line's start.
    s.run("caret.lineStart", &json!({})).unwrap();
    s.run("caret.lineStart", &json!({})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading1]);
}

#[test]
fn home_goes_to_the_first_word_then_to_the_line_start() {
    let p = pyrite_model::Pos::new;
    for (line, word) in [("## Plan of the week", 3), ("  - [ ] call back", 8), ("> [!note] Title", 10), ("plain", 0)] {
        let mut s = session(line);
        s.run("caret.lineEnd", &json!({})).unwrap();
        s.run("caret.lineStart", &json!({})).unwrap();
        assert_eq!(s.tab.sel, crate::Selection::caret(p(0, word)), "{line:?}: the first word");
        s.run("caret.lineStart", &json!({})).unwrap();
        assert_eq!(s.tab.sel.focus, p(0, 0), "{line:?}: from the first word, the line's start");
        s.run("caret.lineStart", &json!({})).unwrap();
        assert_eq!(s.tab.sel.focus, p(0, 0), "{line:?}: the line's start stays");
    }
    // From inside the marks, the line's start; Shift selects up to the first word.
    let mut s = session("- item");
    s.run("select.set", &json!({"anchor": p(0, 1)})).unwrap();
    s.run("caret.lineStart", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, p(0, 0));
    s.run("caret.lineEnd", &json!({})).unwrap();
    s.run("caret.lineStart", &json!({"extend": true})).unwrap();
    assert_eq!(s.tab.sel, crate::Selection { anchor: p(0, 6), focus: p(0, 2) });
    // In a code block, past the indent only.
    let mut s = session("```\n    # not a title\n```");
    s.run("select.set", &json!({"anchor": p(1, 12)})).unwrap();
    s.run("caret.lineStart", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, p(1, 4));
}

#[test]
fn home_and_end_go_to_the_ends_of_the_row_on_screen() {
    let p = pyrite_model::Pos::new;
    // "- one two three four": the window shows it on two rows, "- one two " and "three four".
    let line = "- one two three four";
    let (first, second) = (json!({"rowStart": 0, "rowEnd": 10}), json!({"rowStart": 10, "rowEnd": 20}));
    let mut s = session(line);
    s.run("select.set", &json!({"anchor": p(0, 13)})).unwrap();
    s.run("caret.lineStart", &second).unwrap();
    assert_eq!(s.tab.sel.focus, p(0, 10), "the second row's start, not the first word's");
    s.run("caret.lineEnd", &second).unwrap();
    assert_eq!(s.tab.sel.focus, p(0, 20), "the last row ends with the line");
    s.run("select.set", &json!({"anchor": p(0, 4)})).unwrap();
    s.run("caret.lineEnd", &first).unwrap();
    assert_eq!(s.tab.sel.focus, p(0, 9), "a wrapped row's end: before the space it breaks after");
    s.run("caret.lineEnd", &first).unwrap();
    assert_eq!(s.tab.sel.focus, p(0, 9), "and there it stays");
    s.run("caret.lineStart", &first).unwrap();
    assert_eq!(s.tab.sel.focus, p(0, 2), "the first row: its first word");
    // A row that doesn't hold the caret (another cursor's, an agent's mistake): the whole line.
    s.run("select.set", &json!({"anchor": p(0, 4)})).unwrap();
    s.run("caret.lineEnd", &second).unwrap();
    assert_eq!(s.tab.sel.focus, p(0, 20));
    s.run("caret.lineStart", &json!({"rowStart": 99, "rowEnd": 7})).unwrap();
    assert_eq!(s.tab.sel.focus, p(0, 2));
}

#[test]
fn enter_in_a_list_item_continues_the_list() {
    let mut s = session("  - one");
    s.run("text.enter", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "two"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "  - one\n  - two");
    let mut s = session("9. nine");
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "9. nine\n10. ");
    let mut s = session("- [x] done");
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- [x] done\n- [ ] ");
    assert_eq!(kinds(&s), vec![BlockKind::ListTask { checked: true }, BlockKind::ListTask { checked: false }]);
}

#[test]
fn enter_on_an_empty_list_item_ends_the_list() {
    let mut s = session("- one");
    s.run("text.enter", &json!({})).unwrap();
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- one\n");
    assert_eq!(kinds(&s), vec![BlockKind::ListBullet, BlockKind::Normal]);
}

/// Pyrite never alters what it was not asked to: edit one line, every other byte is kept.
#[test]
fn editing_one_line_keeps_every_other_byte_of_the_file() {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-lossless-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("note.md");
    let original =
        "---\r\ntags:\r\n  - a # why\r\ntitle: 'Q'\r\n---\r\n* star\r\n    1) deep\r\n```\r\n# code\r\n```\r\nlast";
    std::fs::write(&path, original).unwrap();

    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    s.run("file.open", &json!({"path": path.to_str().unwrap()})).unwrap();
    s.run("file.save", &json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " line"})).unwrap();
    s.run("file.save", &json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("{original} line"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn up_and_down_keep_the_column_and_stop_at_the_ends() {
    let mut s = session("abcdef\nxy\n123456");
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 4}})).unwrap();
    s.run("caret.down", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, pyrite_model::Pos::new(1, 2));
    s.run("caret.down", &json!({"extend": true})).unwrap();
    assert_eq!(s.tab.sel.focus, pyrite_model::Pos::new(2, 2));
    assert_eq!(s.selected_text(), "\n12");
    s.run("caret.down", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, s.tab.doc.end());
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("caret.up", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, s.tab.doc.start());
}

/// Owner's bug: Replace run without parameters (from the command palette) must not delete the
/// selected text; it asks for `replace`.
#[test]
fn replace_without_a_replacement_changes_nothing() {
    let mut s = session("keep this word");
    s.run("select.text", &json!({"text": "word"})).unwrap();
    assert!(matches!(s.run("find.replace", &json!({})), Err(crate::CmdError::Params(_))));
    assert_eq!(s.tab.doc.plain_text(), "keep this word");
    s.run("find.replace", &json!({"replace": "term"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "keep this term");
}

/// Clicking a checkbox: only the mark changes (`*` and the indent stay), the caret stays.
#[test]
fn toggling_a_task_by_block_changes_only_its_mark() {
    let mut s = session("intro\n  * [ ] star item\n3. [x] numbered");
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("format.toggleTask", &json!({"block": 1})).unwrap();
    s.run("format.toggleTask", &json!({"block": 2})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "intro\n  * [x] star item\n3. [ ] numbered");
    assert_eq!(s.tab.sel.focus, s.tab.doc.start());
    assert!(s.run("format.toggleTask", &json!({"block": 0})).is_err());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "intro\n  * [x] star item\n3. [x] numbered");
}

#[test]
fn copy_cut_and_paste_use_the_session_clipboard() {
    let mut s = session("one two");
    s.run("select.text", &json!({"text": "two"})).unwrap();
    assert_eq!(s.run("edit.copy", &json!({})).unwrap()["text"], json!("two"));
    s.run("caret.lineStart", &json!({})).unwrap();
    s.run("edit.paste", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "twoone two");
    s.run("select.text", &json!({"text": "one "})).unwrap();
    s.run("edit.cut", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "twotwo");
    assert_eq!(s.clipboard, "one ");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "twoone two");
}

/// Mod+Left / Mod+Right move by word: spaces, then a word or a run of punctuation; at a
/// paragraph's end, to the next paragraph. Mod+Shift extends.
#[test]
fn word_moves_skip_spaces_then_one_word_or_punctuation_run() {
    let mut s = session("say hello, world_1\nnext");
    s.run("caret.docStart", &json!({})).unwrap();
    let mut stops = Vec::new();
    for _ in 0..6 {
        s.run("caret.wordRight", &json!({})).unwrap();
        stops.push((s.tab.sel.focus.block, s.tab.sel.focus.off));
    }
    assert_eq!(stops, [(0, 3), (0, 9), (0, 10), (0, 18), (1, 0), (1, 4)]);
    let mut back = Vec::new();
    for _ in 0..3 {
        s.run("caret.wordLeft", &json!({})).unwrap();
        back.push((s.tab.sel.focus.block, s.tab.sel.focus.off));
    }
    assert_eq!(back, [(1, 0), (0, 18), (0, 11)]);
    s.run("caret.wordLeft", &json!({"extend": true})).unwrap();
    assert_eq!(s.selected_text(), ", ");
    // Accents are word characters, and offsets stay on character boundaries.
    let mut t = session("été déjà");
    t.run("caret.docStart", &json!({})).unwrap();
    t.run("caret.wordRight", &json!({})).unwrap();
    assert_eq!(t.tab.sel.focus.off, "été".len());
}

/// Mod+Up / Mod+Down move to the previous / next paragraph's start, over blank lines.
#[test]
fn paragraph_moves_go_to_paragraph_starts_over_blank_lines() {
    let mut s = session("# Title\n\nfirst para\nsecond\n\n\nlast");
    s.run("caret.docStart", &json!({})).unwrap();
    let mut down = Vec::new();
    for _ in 0..4 {
        s.run("caret.paragraphDown", &json!({})).unwrap();
        down.push((s.tab.sel.focus.block, s.tab.sel.focus.off));
    }
    assert_eq!(down, [(2, 0), (3, 0), (6, 0), (6, 4)]);
    let mut up = Vec::new();
    for _ in 0..3 {
        s.run("caret.paragraphUp", &json!({"extend": true})).unwrap();
        up.push((s.tab.sel.focus.block, s.tab.sel.focus.off));
    }
    assert_eq!(up, [(6, 0), (3, 0), (2, 0)]);
    assert_eq!(s.tab.sel.anchor, pyrite_model::Pos::new(6, 4));
}

/// Mod+Backspace / Mod+Delete delete a word; with a selection, the selection; undo restores.
#[test]
fn delete_word_backward_and_forward() {
    let mut s = session("alpha beta  gamma");
    s.run("text.deleteWordBackward", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "alpha beta  ");
    s.run("text.deleteWordBackward", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "alpha ");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "alpha beta  ");
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.deleteWordForward", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), " beta  ");
    // At a paragraph's edge, the paragraphs join (like Backspace / Delete).
    let mut t = session("a\nb");
    t.run("select.set", &json!({"anchor": {"block": 1, "off": 0}})).unwrap();
    t.run("text.deleteWordBackward", &json!({})).unwrap();
    assert_eq!(t.tab.doc.plain_text(), "ab");
    // Nothing to delete at the very start: no change, no error.
    t.run("caret.docStart", &json!({})).unwrap();
    assert_eq!(t.run("text.deleteWordBackward", &json!({})).unwrap()["changed"], json!(false));
}

/// A foldable callout's title toggles its fold in the view only: the note keeps `[!type]-`,
/// nothing to save, nothing to undo (#18).
#[test]
fn clicking_a_callout_title_folds_it_without_editing_the_note() {
    let mut s = session("> [!faq]- Why?\n> Because.\ntext");
    let text = s.tab.doc.plain_text();
    let folded = |s: &mut Session| {
        s.run("document.render", &json!({"mode": "reading"})).unwrap()["callouts"][0]["folded"].clone()
    };
    assert_eq!(folded(&mut s), json!(true));
    s.run("format.toggleCalloutFold", &json!({"block": 0})).unwrap();
    assert_eq!(folded(&mut s), json!(false));
    assert_eq!((s.tab.doc.plain_text(), s.tab.dirty, s.can_undo()), (text, false, false));
    s.run("format.toggleCalloutFold", &json!({"block": 1})).unwrap();
    assert_eq!(folded(&mut s), json!(true));
}

/// Reading view numbers footnotes in the order of their first reference and gathers the
/// definitions at the end; Live Preview keeps labels and places (#18).
#[test]
fn reading_view_numbers_footnotes_by_first_reference() {
    let mut s = session("[^b]: Bee.\nOne[^a] two[^b].\n[^a]: Ay.");
    let r = s.run("document.render", &json!({"mode": "reading"})).unwrap();
    assert_eq!(r["lines"][1]["shown"], json!("One1 two2."));
    let order: Vec<_> = r["footnotes"].as_array().unwrap().iter().map(|f| f["def"].clone()).collect();
    assert_eq!(order, vec![json!(2), json!(0)], "gathered in reference order");
}

/// Tables edited as tables (owner's request, 2026-11-03): Tab and Shift+Tab go from cell to
/// cell, a new row at the end; Enter goes down a column; Left and Right step over the pipes;
/// rows and columns are added and removed; undo puts each back.
#[test]
fn tables_are_edited_cell_by_cell() {
    let mut s = session("| A | B |\n| --- | --- |\n| 1 | 2 |");
    let caret = |s: &Session| (s.tab.sel.focus.block, s.tab.sel.focus.off);
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 3}, "focus": {"block": 0, "off": 3}})).unwrap();
    s.run("table.nextCell", &json!({})).unwrap();
    assert_eq!(caret(&s), (0, 7), "B's end");
    s.run("table.nextCell", &json!({})).unwrap();
    assert_eq!(caret(&s), (2, 3), "the delimiter is skipped");
    s.run("table.nextCell", &json!({})).unwrap();
    s.run("table.nextCell", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "| A | B |\n| --- | --- |\n| 1 | 2 |\n|  |  |", "a new row");
    assert_eq!(caret(&s), (3, 2));
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    assert_eq!(s.tab.doc.block(3).unwrap().text, "| x |  |");
    s.run("table.prevCell", &json!({})).unwrap();
    assert_eq!(caret(&s), (2, 7));
    s.run("table.nextRow", &json!({})).unwrap();
    assert_eq!(caret(&s), (3, 6), "the empty cell, after its space");
    // Right at a cell's end goes to the next cell's start; Left at its start, back.
    s.run("select.set", &json!({"anchor": {"block": 2, "off": 3}, "focus": {"block": 2, "off": 3}})).unwrap();
    s.run("table.caretRight", &json!({})).unwrap();
    assert_eq!(caret(&s), (2, 6));
    s.run("table.caretLeft", &json!({})).unwrap();
    assert_eq!(caret(&s), (2, 3));
    // Columns: every row, the delimiter too.
    s.run("table.insertColumnRight", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "| A |  | B |\n| --- | --- | --- |\n| 1 |  | 2 |\n| x |  |  |");
    s.run("table.deleteColumn", &json!({})).unwrap();
    assert_eq!(s.tab.doc.block(0).unwrap().text, "| A | B |");
    s.run("table.deleteRow", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "| A | B |\n| --- | --- |\n| x |  |");
    assert!(s.run("table.deleteRow", &json!({})).is_ok());
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 2}, "focus": {"block": 0, "off": 2}})).unwrap();
    assert!(s.run("table.deleteRow", &json!({})).is_err(), "the header stays");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "| A | B |\n| --- | --- |\n| x |  |");
    // Outside a table the commands say why.
    let mut t = session("text");
    assert!(matches!(t.run("table.nextCell", &json!({})), Err(crate::CmdError::Disabled(_))));
    t.run("table.insert", &json!({"rows": 1, "columns": 2})).unwrap();
    assert_eq!(t.tab.doc.plain_text(), "text\n| Column 1 | Column 2 |\n| --- | --- |\n|  |  |");
    assert_eq!(t.selected_text(), "Column 1");
}

/// Backspace and Delete stay in their cell (owner's bug, 2026-11-03: deleting a cell's last
/// character took its pipe too, with the next press): at a cell's start, or in an emptied
/// cell, they delete nothing; a word at a time stops at the cell's edge.
#[test]
fn deleting_in_a_cell_keeps_the_pipes() {
    let mut s = session("| ab | cd |\n| --- | --- |\n| x | y |");
    let at = |s: &mut Session, block: usize, off: usize| {
        s.run("select.set", &json!({"anchor": {"block": block, "off": off}, "focus": {"block": block, "off": off}}))
            .unwrap();
    };
    at(&mut s, 2, 3);
    for _ in 0..4 {
        s.run("table.deleteBackward", &json!({})).unwrap();
    }
    assert_eq!(s.tab.doc.block(2).unwrap().text, "|  | y |", "x went, the pipes stay");
    s.run("text.insert", &json!({"text": "z"})).unwrap();
    assert_eq!(s.tab.doc.block(2).unwrap().text, "| z | y |", "typed back into the cell");
    // Delete at a cell's end deletes nothing; inside, a character.
    at(&mut s, 2, 7);
    s.run("table.deleteForward", &json!({})).unwrap();
    assert_eq!(s.tab.doc.block(2).unwrap().text, "| z | y |");
    at(&mut s, 2, 6);
    for _ in 0..3 {
        s.run("table.deleteForward", &json!({})).unwrap();
    }
    assert_eq!(s.tab.doc.block(2).unwrap().text, "| z |  |");
    // A word at a time, within the cell.
    at(&mut s, 0, 4);
    s.run("table.deleteBackward", &json!({"word": true})).unwrap();
    s.run("table.deleteBackward", &json!({"word": true})).unwrap();
    assert_eq!(s.tab.doc.block(0).unwrap().text, "|  | cd |");
    at(&mut s, 0, 5);
    s.run("table.deleteForward", &json!({"word": true})).unwrap();
    s.run("table.deleteForward", &json!({"word": true})).unwrap();
    assert_eq!(s.tab.doc.block(0).unwrap().text, "|  |  |");
}

/// The table's menu (owner's request, 2026-11-03, after Obsidian, LibreOffice and Word):
/// rows and columns move, a column is aligned, rows and columns are added at the end (the
/// table's `+`), the table is deleted.
#[test]
fn tables_rows_and_columns_move_align_and_grow() {
    let mut s = session("before\n| A | B |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\nafter");
    let at = |s: &mut Session, block: usize, off: usize| {
        s.run("select.set", &json!({"anchor": {"block": block, "off": off}, "focus": {"block": block, "off": off}}))
            .unwrap();
    };
    at(&mut s, 3, 2);
    assert!(s.run("table.moveRowUp", &json!({})).is_err(), "the header stays on top");
    s.run("table.moveRowDown", &json!({})).unwrap();
    assert_eq!(s.tab.doc.block(3).unwrap().text, "| 3 | 4 |");
    assert_eq!(s.tab.doc.block(4).unwrap().text, "| 1 | 2 |");
    assert_eq!(s.tab.sel.focus.block, 4, "the caret goes with its row");
    assert!(s.run("table.moveRowDown", &json!({})).is_err(), "the last row");
    s.run("table.moveColumnRight", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "before\n| B | A |\n| --- | --- |\n| 4 | 3 |\n| 2 | 1 |\nafter");
    s.run("table.alignColumn", &json!({"align": "center"})).unwrap();
    assert_eq!(s.tab.doc.block(2).unwrap().text, "| --- | :---: |");
    s.run("table.alignColumn", &json!({"align": "right"})).unwrap();
    assert_eq!(s.tab.doc.block(2).unwrap().text, "| --- | ---: |");
    // The `+` under the table and at its right: from any of its lines, the caret elsewhere.
    at(&mut s, 0, 0);
    s.run("table.addRow", &json!({"block": 1})).unwrap();
    assert_eq!(s.tab.doc.block(5).unwrap().text, "|  |  |");
    s.run("table.addColumn", &json!({"block": 1})).unwrap();
    assert_eq!(s.tab.doc.block(1).unwrap().text, "| B | A |  |");
    assert_eq!(s.tab.doc.block(2).unwrap().text, "| --- | ---: | --- |");
    assert!(s.run("table.addRow", &json!({"block": 0})).is_err(), "not a table's line");
    s.run("table.delete", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "before\nafter");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.block(1).unwrap().text, "| B | A |  |");
    // The owner's sample table: no spaces around the pipes.
    let mut t = session("| Test premier tableau|Test deuxième tableau |\n| --- | --- |\n|  |  |");
    at(&mut t, 0, 21);
    t.run("table.moveColumnRight", &json!({})).unwrap();
    assert_eq!(t.tab.doc.block(0).unwrap().text, "| Test deuxième tableau | Test premier tableau |");
}

fn typed_vault(name: &str, body: &str) -> (Session, std::path::PathBuf) {
    let (root, mut s) = temp_vault(name);
    std::fs::write(root.join("A.md"), format!("---\n{body}\n---\nbody\n")).unwrap();
    s.run("vault.open", &json!({"path": root.display().to_string()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    (s, root)
}

fn prop(s: &mut Session, key: &str) -> serde_json::Value {
    let all = s.run("props.list", &json!({})).unwrap();
    all["properties"].as_array().unwrap().iter().find(|p| p["key"] == key).cloned().unwrap()
}

/// A name takes a type for the whole vault, which comes back with it and checks the values.
#[test]
fn a_property_has_a_type_in_the_whole_vault() {
    let (mut s, root) = typed_vault("typed", "due: 2026-11-05\ndone: true\ncount: 3\ntitle: Plan\nmix: [a, b]");
    assert_eq!(prop(&mut s, "due")["kind"], "date");
    assert_eq!(prop(&mut s, "due")["assigned"], false);
    assert_eq!(prop(&mut s, "done")["kind"], "checkbox");
    assert_eq!(prop(&mut s, "count")["kind"], "number");
    assert_eq!(prop(&mut s, "mix")["kind"], "multitext");
    assert_eq!(prop(&mut s, "title")["kind"], "text");

    // A chosen type checks what is written, and what doesn't fit yet shows it.
    s.run("props.setType", &json!({"key": "title", "kind": "date"})).unwrap();
    let title = prop(&mut s, "title");
    assert_eq!((&title["kind"], &title["assigned"], &title["fits"]), (&json!("date"), &json!(true), &json!(false)));
    let bad = s.run("props.editProperty", &json!({"key": "title", "value": "soon"})).unwrap_err();
    assert!(bad.to_string().contains("isn't a value of type date"), "{bad}");
    s.run("props.editProperty", &json!({"key": "title", "value": "2026-12-01"})).unwrap();
    assert_eq!(prop(&mut s, "title")["fits"], true);
    s.run("props.setType", &json!({"key": "count", "kind": "multitext"})).unwrap();
    s.run("props.editProperty", &json!({"key": "count", "value": "x, y"})).unwrap();
    assert_eq!(prop(&mut s, "count")["value"], json!(["x", "y"]));

    let saved = std::fs::read_to_string(root.join(".pyrite/types.json")).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["types"]["title"], "date");

    // Another session of the vault finds them; a list file from Obsidian is only read.
    let mut again = Session::new(pyrite_model::Document::new());
    again.access = crate::FileAccess::Unrestricted;
    again.run("vault.open", &json!({"path": root.display().to_string()})).unwrap();
    again.run("file.open", &json!({"path": "A.md"})).unwrap();
    assert_eq!(prop(&mut again, "title")["kind"], "date");

    let (other, mut third) = temp_vault("typed-props-obsidian");
    std::fs::create_dir_all(other.join(".obsidian")).unwrap();
    std::fs::write(other.join(".obsidian/types.json"), r#"{"types":{"Due":"date","x":"nonsense","t":"tags"}}"#)
        .unwrap();
    std::fs::write(other.join("B.md"), "---\ndue: later\n---\n").unwrap();
    third.run("vault.open", &json!({"path": other.display().to_string()})).unwrap();
    third.run("file.open", &json!({"path": "B.md"})).unwrap();
    assert_eq!(prop(&mut third, "due")["kind"], "date", "a name's case doesn't matter");
    assert!(!third.property_types.contains_key("x"));
    third.run("props.setType", &json!({"key": "due", "kind": "text"})).unwrap();
    assert!(std::fs::read_to_string(other.join(".obsidian/types.json")).unwrap().contains("\"date\""));
    assert!(std::fs::read_to_string(other.join(".pyrite/types.json")).unwrap().contains("\"text\""));
}

#[test]
fn some_names_keep_their_type() {
    let (mut s, _root) = typed_vault("fixed-types", "tags: a, b\naliases: [x]\nmap:\n  sub: 1");
    assert_eq!(prop(&mut s, "tags")["kind"], "tags");
    assert_eq!(prop(&mut s, "tags")["fits"], true);
    assert_eq!(prop(&mut s, "aliases")["kind"], "aliases");
    let refused = s.run("props.setType", &json!({"key": "Tags", "kind": "text"})).unwrap_err();
    assert!(refused.to_string().contains("always of type tags"), "{refused}");

    // A list's items are clean, and a tag has no `#`.
    s.run("props.editProperty", &json!({"key": "tags", "items": ["#x", " y ", "x", ""]})).unwrap();
    assert_eq!(prop(&mut s, "tags")["value"], json!(["x", "y"]));
    s.run("props.setType", &json!({"key": "n", "kind": "number"})).unwrap();
    let wrong = s.run("props.addProperty", &json!({"key": "n", "items": ["1"]}));
    assert!(wrong.unwrap_err().to_string().contains("isn't a list"));

    // Nested values stay as they are until edited as YAML.
    assert_eq!(prop(&mut s, "map")["fits"], false);
    let nested = s.run("props.editProperty", &json!({"key": "map", "value": "x"})).unwrap_err();
    assert!(nested.to_string().contains("nested"), "{nested}");
    for bad in ["a:b", "#x", "- y", "\"q", ""] {
        assert!(s.run("props.addProperty", &json!({"key": bad})).is_err(), "{bad}");
    }
}

/// Renaming keeps the property's place, and the file can be edited as YAML.
#[test]
fn properties_are_renamed_and_edited_as_yaml() {
    let (mut s, root) = typed_vault("yaml", "b: 1 # why\na: 2");
    let order = |s: &mut Session| -> Vec<String> {
        let all = s.run("props.list", &json!({})).unwrap();
        all["properties"].as_array().unwrap().iter().map(|p| p["key"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(order(&mut s), ["b", "a"]);
    assert!(s.run("props.renameProperty", &json!({"key": "b", "name": "a"})).is_err());
    s.run("props.renameProperty", &json!({"key": "b", "name": "c"})).unwrap();
    assert_eq!(order(&mut s), ["c", "a"]);
    s.run("file.save", &json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("A.md")).unwrap(), "---\nc: 1 # why\na: 2\n---\nbody\n");

    let list = s.run("props.list", &json!({})).unwrap();
    assert_eq!(list["source"], "c: 1 # why\na: 2");
    s.run("props.setSource", &json!({"yaml": "z: [p, q]\n# kept"})).unwrap();
    assert_eq!(prop(&mut s, "z")["value"], json!(["p", "q"]));
    assert!(s.run("props.setSource", &json!({"yaml": "---"})).is_err());
    s.run("file.save", &json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("A.md")).unwrap(), "---\nz: [p, q]\n# kept\n---\nbody\n");
}

/// The vault knows every property name, and a note's `tags` count as tags.
/// Found by the fuzzer (2026-12-22): a name that ends in a space YAML keeps, the no-break one a
/// French keyboard puts before a colon, was read as the property without it.
#[test]
fn a_property_is_the_one_of_exactly_that_name() {
    let mut s = Session::new(
        pyrite_formats::read(pyrite_formats::Format::Markdown, "---\nstatus: a\nstatus\u{a0}: b\n---\nx\n".as_bytes())
            .unwrap(),
    );
    let source = |s: &Session| pyrite_formats::frontmatter_source(&s.tab.doc);
    s.run("props.editProperty", &json!({"key": "status\u{a0}", "value": "c"})).unwrap();
    assert_eq!(source(&s), "status: a\nstatus\u{a0}: c");
    s.run("props.renameProperty", &json!({"key": "status\u{a0}", "name": "state"})).unwrap();
    assert_eq!(source(&s), "status: a\nstate: c");
    s.run("props.editProperty", &json!({"key": " status ", "value": "d"})).unwrap();
    assert_eq!(source(&s), "status: d\nstate: c", "white space typed around a name is nothing");
}

#[test]
fn the_index_knows_properties_and_their_tags() {
    let (mut s, root) = typed_vault("index-props", "status: draft\ntags: [alpha, \"#beta\"]");
    std::fs::write(root.join("B.md"), "---\nstatus: done\ntag: gamma delta\n---\n#inline\n").unwrap();
    s.run("vault.open", &json!({"path": root.display().to_string()})).unwrap();
    let all = s.run("props.listAll", &json!({})).unwrap();
    let names: Vec<(String, u64)> = all["properties"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["name"].as_str().unwrap().to_string(), p["notes"].as_u64().unwrap()))
        .collect();
    assert_eq!(names, [("status".to_string(), 2), ("tag".to_string(), 1), ("tags".to_string(), 1)]);
    for tag in ["alpha", "beta", "gamma", "delta", "inline"] {
        assert!(!s.graph.notes_with_tag(tag).is_empty(), "{tag}");
    }
    let found = s.run("search.global", &json!({"query": "tag:#alpha"})).unwrap();
    assert_eq!(found["results"].as_array().unwrap().len(), 1);

    // A note saved again counts once; one without properties no longer counts.
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    s.run("props.removeProperty", &json!({"key": "status"})).unwrap();
    s.run("props.removeProperty", &json!({"key": "tag"})).unwrap();
    s.run("file.save", &json!({})).unwrap();
    assert_eq!(s.graph.properties.get("status"), Some(&1));
    assert_eq!(s.graph.properties.get("tag"), None);
}

/// Alt+Up and Alt+Down move the caret's line, or the selection's lines, past the line next to
/// them; the caret and the selection go with the text, one undo step puts it back; a
/// selection ending at a line's very start doesn't take that line; nothing moves past the ends.
#[test]
fn lines_move_up_and_down() {
    let mut s = session("one\ntwo\nthree\nfour");
    let place = |s: &mut Session, a: (usize, usize), f: (usize, usize)| {
        let at = |(block, off): (usize, usize)| json!({"block": block, "off": off});
        s.run("select.set", &json!({"anchor": at(a), "focus": at(f)})).unwrap();
    };
    assert_eq!(s.by_shortcut("Alt+Up").map(|c| c.id), Some("edit.moveLineUp"));
    assert_eq!(s.by_shortcut("Alt+Down").map(|c| c.id), Some("edit.moveLineDown"));

    place(&mut s, (1, 2), (1, 2));
    s.run("edit.moveLineDown", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one\nthree\ntwo\nfour");
    assert_eq!(s.tab.sel.focus, pyrite_model::Pos::new(2, 2));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one\ntwo\nthree\nfour");

    place(&mut s, (1, 1), (2, 3));
    s.run("edit.moveLineUp", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "two\nthree\none\nfour");
    assert_eq!((s.tab.sel.anchor, s.tab.sel.focus), (pyrite_model::Pos::new(0, 1), pyrite_model::Pos::new(1, 3)));

    place(&mut s, (0, 0), (1, 0));
    s.run("edit.moveLineDown", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "three\ntwo\none\nfour", "the line the selection ends at stays");

    place(&mut s, (0, 1), (0, 1));
    s.run("edit.moveLineUp", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, pyrite_model::Pos::new(0, 1), "already on top");
    place(&mut s, (3, 1), (3, 1));
    s.run("edit.moveLineDown", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "three\ntwo\none\nfour", "already at the bottom");
    assert_eq!(s.tab.sel.focus, pyrite_model::Pos::new(3, 1));
}

/// What a line is follows its place: a line moved into a code block is code.
#[test]
fn a_moved_line_is_what_its_new_place_makes_it() {
    let mut s = session("# Title\n```\ncode\n```");
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    s.run("edit.moveLineDown", &json!({})).unwrap();
    s.run("edit.moveLineDown", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "```\ncode\n# Title\n```");
    assert_eq!(s.tab.doc.block(2).map(|b| b.kind), Some(BlockKind::CodeBlock));
}

/// A session on `text` with cursors at these (line, offset), the last placed kept (the default).
fn with_cursors(text: &str, at: &[(usize, usize)]) -> Session {
    with_cursors_keeping("last", text, at)
}

/// A session on `text` with cursors at these (line, offset), `kept` (`last`, `first`) the one
/// that stays.
fn with_cursors_keeping(kept: &str, text: &str, at: &[(usize, usize)]) -> Session {
    let mut s = session(text);
    s.run("editor.setKeptCursor", &json!({"cursor": kept})).unwrap();
    for (i, &(block, off)) in at.iter().enumerate() {
        let p = json!({"block": block, "off": off});
        let id = if i == 0 { "select.set" } else { "select.addCursor" };
        let params = if i == 0 { json!({"anchor": p, "focus": p}) } else { json!({"at": p}) };
        s.run(id, &params).unwrap();
    }
    s
}

/// Typing, deleting and Enter act at every cursor, on one line or many, as one undo step that
/// gives the cursors back; each cursor stays where its text went.
#[test]
fn several_cursors_edit_at_each() {
    let mut s = with_cursors("ab\ncd\nef", &[(0, 1), (1, 1), (2, 1)]);
    s.run("text.insert", &json!({"text": "XY"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "aXYb\ncXYd\neXYf");
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "aXb\ncXd\neXf");
    assert_eq!(crate::cursors::all(&s).len(), 3);
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "aX\nb\ncX\nd\neX\nf");
    let mut carets: Vec<usize> = crate::cursors::all(&s).iter().map(|c| c.focus.block).collect();
    carets.sort_unstable();
    assert_eq!(carets, vec![1, 3, 5]);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "aXb\ncXd\neXf");
    assert_eq!(crate::cursors::all(&s).len(), 3, "undo gives the cursors back");

    // Several on one line.
    let mut s = with_cursors("a b c", &[(0, 1), (0, 3), (0, 5)]);
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a! b! c!");
    // A multi-line paste at each, and a selection replaced among carets.
    let mut s = with_cursors("ab\ncd", &[(0, 2), (1, 2)]);
    s.run("edit.paste", &json!({"text": "1\n2"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "ab1\n2\ncd1\n2");
}

/// Shift and a caret key extend every cursor's selection; those that meet become one. Bold
/// wraps each selection. A caret key without Shift leaves one cursor, the last placed, and
/// moves it (owner's bug of 2026-11-13, the last placed since 2026-12-14); the first placed
/// when the setting says so.
#[test]
fn several_cursors_select_together_and_a_move_leaves_one() {
    let mut s = with_cursors("abc\nabc", &[(0, 1), (1, 1)]);
    s.run("caret.right", &json!({"extend": true})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a**b**c\na**b**c");
    let mut s = with_cursors("abc\nabc", &[(0, 1), (1, 1)]);
    s.run("caret.docEnd", &json!({"extend": true})).unwrap();
    assert!(s.tab.others.is_empty(), "both went to the same place");
    let p = pyrite_model::Pos::new;
    for (key, to) in [("caret.right", p(0, 2)), ("caret.down", p(1, 1)), ("caret.lineEnd", p(0, 3))] {
        let mut s = with_cursors_keeping("first", "abc\nabc", &[(0, 1), (1, 1)]);
        s.run(key, &json!({})).unwrap();
        assert_eq!((s.tab.others.len(), s.tab.sel), (0, crate::Selection::caret(to)), "first, {key}");
    }
    for (key, to) in [("caret.right", p(1, 2)), ("caret.up", p(0, 1)), ("caret.lineStart", p(1, 0))] {
        let mut s = with_cursors("abc\nabc", &[(0, 1), (1, 1)]);
        s.run(key, &json!({})).unwrap();
        assert_eq!((s.tab.others.len(), s.tab.sel), (0, crate::Selection::caret(to)), "last, {key}");
    }
    // A command for one place leaves the main cursor only; Keep One Cursor too.
    let mut s = with_cursors("abc\nabc", &[(0, 1), (1, 1)]);
    s.run("format.heading", &json!({"level": 1})).unwrap();
    assert!(s.tab.others.is_empty());
    let mut s = with_cursors("abc\nabc", &[(0, 1), (1, 1)]);
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}})).unwrap();
    assert!(s.tab.others.is_empty());
    let mut s = with_cursors("abc\nabc", &[(0, 1), (1, 1)]);
    s.run("select.clearCursors", &json!({})).unwrap();
    assert_eq!((s.tab.others.len(), s.tab.sel.focus), (0, pyrite_model::Pos::new(1, 1)), "the last placed");
    let mut s = with_cursors_keeping("first", "abc\nabc", &[(0, 1), (1, 1)]);
    s.run("select.clearCursors", &json!({})).unwrap();
    assert_eq!((s.tab.others.len(), s.tab.sel.focus), (0, pyrite_model::Pos::new(0, 1)), "the first placed");
}

/// With the setting on, the caret keys without Shift move every cursor, as Obsidian's do;
/// those that meet become one. Off (the default), they leave one.
#[test]
fn the_caret_keys_can_move_every_cursor() {
    let p = pyrite_model::Pos::new;
    let mut s = with_cursors("abc\nabc\nabc", &[(0, 1), (2, 1)]);
    s.run("editor.setMoveAllCursors", &json!({"value": true})).unwrap();
    s.run("caret.right", &json!({})).unwrap();
    assert_eq!(crate::cursors::all(&s).len(), 2, "both moved");
    s.run("text.insert", &json!({"text": "|"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "ab|c\nabc\nab|c");
    s.run("caret.lineStart", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "-"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "-ab|c\nabc\n-ab|c");
    s.run("caret.down", &json!({})).unwrap();
    assert_eq!(crate::cursors::all(&s).len(), 2, "the last line's stays at its line");
    s.run("caret.docEnd", &json!({})).unwrap();
    assert_eq!((s.tab.others.len(), s.tab.sel), (0, crate::Selection::caret(p(2, 5))), "met, made one");
    // A command for one place still leaves one.
    let mut s = with_cursors("abc\nabc", &[(0, 1), (1, 1)]);
    s.run("editor.setMoveAllCursors", &json!({"value": true})).unwrap();
    s.run("format.heading", &json!({"level": 1})).unwrap();
    assert!(s.tab.others.is_empty());
}

/// Alt+click on a cursor removes it; above and below add one on the next line, in its column;
/// Mod+D picks the word, then each occurrence, going round the note.
#[test]
fn cursors_are_added_and_removed() {
    let mut s = with_cursors("abc\nabc", &[(0, 1), (1, 1)]);
    s.run("select.addCursor", &json!({"at": {"block": 0, "off": 1}})).unwrap();
    assert!(s.tab.others.is_empty(), "there was one there");
    // The main cursor is the last placed, wherever the others go (or the first, by the
    // setting); removed, the first in the note takes its place.
    let s = with_cursors("abc\nabc\nabc", &[(1, 1), (2, 1), (0, 1)]);
    assert_eq!(s.tab.sel.focus, pyrite_model::Pos::new(0, 1));
    let mut s = with_cursors_keeping("first", "abc\nabc\nabc", &[(1, 1), (2, 1), (0, 1)]);
    assert_eq!(s.tab.sel.focus, pyrite_model::Pos::new(1, 1));
    s.run("select.addCursor", &json!({"at": {"block": 1, "off": 1}})).unwrap();
    assert_eq!((s.tab.others.len(), s.tab.sel.focus), (1, pyrite_model::Pos::new(0, 1)));

    let mut s = with_cursors("abc\nab\nabc\nabc", &[(1, 2)]);
    assert_eq!(s.by_shortcut("Mod+Alt+Down").map(|c| c.id), Some("select.addCursorBelow"));
    s.run("select.addCursorBelow", &json!({})).unwrap();
    s.run("select.addCursorBelow", &json!({})).unwrap();
    s.run("select.addCursorAbove", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "|"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "ab|c\nab|\nab|c\nab|c");

    let mut s = with_cursors("one two one\nthree one", &[(0, 9)]);
    assert_eq!(s.by_shortcut("Mod+D").map(|c| c.id), Some("select.addNextOccurrence"));
    for _ in 0..4 {
        s.run("select.addNextOccurrence", &json!({})).unwrap();
    }
    s.run("text.insert", &json!({"text": "1"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "1 two 1\nthree 1", "a fourth press finds nothing new");
}

/// Dragging the selection moves its text, across lines, or copies it; it stays selected.
#[test]
fn the_selection_moves_or_copies() {
    let drag = |text: &str, sel: ((usize, usize), (usize, usize)), to: (usize, usize), copy: bool| {
        let mut s = session(text);
        let p = |(block, off): (usize, usize)| json!({"block": block, "off": off});
        s.run("select.set", &json!({"anchor": p(sel.0), "focus": p(sel.1)})).unwrap();
        s.run("edit.moveSelection", &json!({"to": p(to), "copy": copy})).unwrap();
        let picked = s.selected_text();
        (s.tab.doc.plain_text(), picked)
    };
    let word = ((0, 0), (0, 3));
    assert_eq!(drag("one two", word, (0, 7), false), (" twoone".into(), "one".into()), "later on its line");
    assert_eq!(drag("a one", ((0, 2), (0, 5)), (0, 0), false), ("onea ".into(), "one".into()), "earlier");
    assert_eq!(drag("one\ntwo", word, (1, 3), false), ("\ntwoone".into(), "one".into()), "to another line");
    assert_eq!(drag("one\ntwo", ((0, 2), (1, 1)), (1, 3), false), ("onwoe\nt".into(), "e\nt".into()), "several lines");
    assert_eq!(drag("one two", word, (0, 2), false), ("one two".into(), "one".into()), "into itself");
    assert_eq!(drag("one two", word, (0, 7), true), ("one twoone".into(), "one".into()), "copied");
}

/// A small dictionary of our own, in a folder of its own (`name.aff`, `name.dic`).
fn spelling_session(dir: &str, name: &str) -> (std::path::PathBuf, Session) {
    let folder = std::env::temp_dir().join(format!("pyrite-spell-{dir}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join(format!("{name}.aff")),
        "SET UTF-8\nTRY abcdefghijklmnopqrstuvwxyzé\nSFX S Y 1\nSFX S 0 s .\n",
    )
    .unwrap();
    std::fs::write(folder.join(format!("{name}.dic")), "4\nchat/S\nété\nbonjour\nmaison/S\n").unwrap();
    let mut s = session("");
    s.spell.folders = vec![folder.clone()];
    (folder, s)
}

/// A dictionary chosen checks the note's prose, not its code; a word added is known;
/// suggestions come from it; off, nothing is flagged. Without a dictionary nothing is.
#[test]
fn spelling_is_checked_with_the_dictionary_chosen() {
    let (folder, mut s) = spelling_session("check", "xx");
    let wrong = |s: &mut Session, p: serde_json::Value| -> Vec<String> {
        let r = s.run("spell.check", &p).unwrap();
        r["misspelled"].as_array().unwrap().iter().map(|m| m["word"].as_str().unwrap().to_string()).collect()
    };
    let text = json!({"text": "bonjour chats bonjuor `zzzz`\n```\nzzzz\n```"});
    assert!(wrong(&mut s, text.clone()).is_empty(), "no dictionary in use");
    assert_eq!(s.run("spell.dictionaries", &json!({})).unwrap()["dictionaries"][0]["name"], json!("xx"));

    s.run("spell.toggleLanguage", &json!({"language": "xx"})).unwrap();
    assert_eq!(wrong(&mut s, text.clone()), vec!["bonjuor"]);
    let r = s.run("spell.suggest", &json!({"word": "bonjuor"})).unwrap();
    assert_eq!(r["suggestions"][0], json!("bonjour"));

    s.run("spell.addWord", &json!({"word": "bonjuor"})).unwrap();
    assert!(wrong(&mut s, text.clone()).is_empty(), "a word added is known");
    s.run("spell.removeWord", &json!({"word": "bonjuor"})).unwrap();
    assert_eq!(wrong(&mut s, text.clone()).len(), 1);

    s.run("spell.toggle", &json!({"value": false})).unwrap();
    assert!(wrong(&mut s, text.clone()).is_empty(), "off");
    s.run("spell.toggle", &json!({"value": true})).unwrap();
    s.run("spell.toggleLanguage", &json!({"language": "xx"})).unwrap();
    assert!(!s.spell.is_active(), "the last dictionary left");
    assert!(s.run("spell.toggleLanguage", &json!({"language": "nope"})).is_err());
    let _ = std::fs::remove_dir_all(&folder);
}

/// Latin-1 system dictionaries work: `SET` says so, the words keep their accents.
#[test]
fn a_latin_1_dictionary_is_read() {
    let (folder, mut s) = spelling_session("latin", "yy");
    std::fs::write(folder.join("yy.aff"), b"SET ISO8859-1\nTRY abc\n").unwrap();
    std::fs::write(folder.join("yy.dic"), b"1\n\xE9t\xE9\n").unwrap();
    s.run("spell.toggleLanguage", &json!({"language": "yy"})).unwrap();
    assert!(s.spell.is_active(), "{:?}", s.spell.problem());
    assert!(s.spell.knows("été"));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn tab_indents_a_list_item_and_shift_tab_brings_it_back() {
    let mut s = session("- one\n- two");
    assert_eq!(s.by_shortcut("Tab").map(|c| c.id), Some("edit.indent"));
    assert_eq!(s.by_shortcut("Shift+Tab").map(|c| c.id), Some("edit.unindent"));
    let end = s.tab.sel.focus;
    s.run("edit.indent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- one\n\t- two");
    assert_eq!(s.tab.sel.focus, Pos::new(end.block, end.off + 1), "the caret stays on its letter");
    assert_eq!(kinds(&s), vec![BlockKind::ListBullet, BlockKind::ListBullet]);
    s.run("edit.unindent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- one\n- two");
    assert_eq!(s.tab.sel.focus, end);
    s.run("edit.unindent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- one\n- two", "nothing left to remove");
}

#[test]
fn tab_on_a_caret_outside_a_list_indents_its_line() {
    let mut s = session("ab");
    s.run("caret.left", &json!({})).unwrap();
    s.run("edit.indent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "\tab");
    assert_eq!(s.tab.sel.focus, Pos::new(0, 2), "the caret stays on its letter");
}

#[test]
fn indent_takes_every_line_of_the_selection_but_blank_ones() {
    let mut s = session("a\n\nb\nc");
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 1}, "focus": {"block": 3, "off": 0}})).unwrap();
    s.run("edit.indent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "\ta\n\n\tb\nc", "a selection ending at a line's start leaves it");
    assert_eq!(s.tab.sel.anchor, Pos::new(0, 2));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a\n\nb\nc", "one undo step");
}

#[test]
fn unindent_removes_one_level_of_spaces_at_most() {
    let mut s = session("      deep");
    s.run("edit.unindent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "  deep");
    s.run("edit.unindent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "deep", "what indent is left, even short of a level");
}

#[test]
fn delete_line_keeps_the_column_on_the_line_that_follows() {
    let mut s = session("first\nsecond\nthird");
    assert_eq!(s.by_shortcut("Mod+Shift+K").map(|c| c.id), Some("edit.deleteLine"));
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 3}, "focus": {"block": 1, "off": 3}})).unwrap();
    s.run("edit.deleteLine", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "first\nthird");
    assert_eq!(s.tab.sel.focus, Pos::new(1, 3));
}

#[test]
fn delete_line_at_the_end_goes_up_and_the_only_line_empties() {
    let mut s = session("first\nlast");
    s.run("edit.deleteLine", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "first");
    assert_eq!(s.tab.sel.focus, Pos::new(0, 5));
    s.run("edit.deleteLine", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "");
    assert_eq!(s.tab.sel.focus, Pos::new(0, 0));
}

#[test]
fn delete_line_lands_on_a_character_boundary() {
    let mut s = session("abc\néé");
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 3}, "focus": {"block": 0, "off": 3}})).unwrap();
    s.run("edit.deleteLine", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(0, 2), "column 3 is inside `é`");
}

#[test]
fn delete_line_takes_every_line_of_the_selection() {
    let mut s = session("a\nb\nc\nd");
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 2, "off": 1}})).unwrap();
    s.run("edit.deleteLine", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a\nd");
}

#[test]
fn a_footnote_takes_the_next_number_and_the_caret_goes_to_its_definition() {
    let mut s = session("Some text");
    s.run("format.insertFootnote", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "Some text[^1]\n\n[^1]: ");
    s.run("text.insert", &json!({"text": "why"})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("format.insertFootnote", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "[^2]Some text[^1]\n\n[^1]: why\n[^2]: ", "definitions stay together");
    assert_eq!(s.tab.sel.focus, s.tab.doc.end());
}

#[test]
fn named_footnotes_take_no_number() {
    let mut s = session("a[^note] b[^7x]");
    let r = s.run("format.insertFootnote", &json!({})).unwrap();
    assert_eq!(r["number"], 1);
}

#[test]
fn a_callout_takes_the_selected_lines_in() {
    let mut s = session("one\ntwo");
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 1}, "focus": {"block": 1, "off": 1}})).unwrap();
    s.run("format.insertCallout", &json!({"kind": "warning"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "> [!warning]\n> one\n> two");
    assert_eq!(s.tab.sel.anchor, Pos::new(1, 3));
    assert_eq!(s.tab.sel.focus, Pos::new(2, 3));
    assert!(s.run("format.insertCallout", &json!({"kind": "a b]"})).is_err());
}

#[test]
fn an_empty_callout_leaves_the_caret_ready_to_write() {
    let mut s = session("");
    s.run("format.insertCallout", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "body"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "> [!note]\n> body");
}

#[test]
fn a_math_block_sits_on_its_own_lines_and_holds_the_selections_lines() {
    let mut s = session("above\nx = 1\nbelow");
    s.run("select.text", &json!({"text": "= 1"})).unwrap();
    s.run("format.insertMath", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "above\n$$\nx = 1\n$$\nbelow");
    assert_eq!(s.selected_text(), "= 1");
    let mut s = session("");
    s.run("format.insertMath", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "x^2"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "$$\nx^2\n$$");
}

#[test]
fn a_rule_never_turns_the_text_above_into_a_heading() {
    let mut s = session("title");
    s.run("format.insertRule", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "title\n\n---\n");
    assert_eq!(s.tab.sel.focus, s.tab.doc.end());
    let mut s = session("a\n\n");
    s.run("format.insertRule", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a\n\n---\n", "the blank line is already there");
    let mut s = session("a\n");
    s.run("format.insertRule", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a\n\n---\n");
}

#[test]
fn inserts_that_would_break_a_fence_are_disabled_in_code() {
    let mut s = session("```\ncode\n```");
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 1}, "focus": {"block": 1, "off": 1}})).unwrap();
    for id in ["format.insertCallout", "format.insertMath", "format.insertRule"] {
        assert!(s.run(id, &json!({})).is_err(), "{id}");
    }
}

#[test]
fn a_comment_goes_around_the_selection_and_comes_off() {
    let mut s = session("hello world");
    s.run("select.text", &json!({"text": "world"})).unwrap();
    s.run("format.toggleComment", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "hello %%world%%");
    assert_eq!(s.selected_text(), "world");
    s.run("format.toggleComment", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "hello world");
    assert_eq!(s.selected_text(), "world");
}

#[test]
fn a_comment_at_the_caret_opens_and_closes_around_it() {
    let mut s = session("ab");
    s.run("format.toggleComment", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "ab%%%%");
    assert_eq!(s.tab.sel.focus, Pos::new(0, 4));
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.run("format.toggleComment", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "abx");
    assert_eq!(s.tab.sel.focus, Pos::new(0, 3));
}

#[test]
fn a_comment_spans_the_lines_of_a_selection() {
    let mut s = session("one\ntwo");
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 1}, "focus": {"block": 1, "off": 2}})).unwrap();
    s.run("format.toggleComment", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "o%%ne\ntw%%o");
    assert_eq!(s.selected_text(), "ne\ntw");
    s.run("format.toggleComment", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one\ntwo");
    assert_eq!(s.selected_text(), "ne\ntw");
}

#[test]
fn clear_formatting_removes_the_marks_it_touches() {
    let mut s = session("a **b** *c* ~~d~~ ==e== `f` [[g]] **h**");
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 33}})).unwrap();
    s.run("format.clear", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a b c d e f [[g]] **h**");
    assert_eq!(s.selected_text(), "a b c d e f [[g]]");
}

#[test]
fn clear_formatting_at_the_caret_takes_the_line_and_keeps_its_prefix() {
    let mut s = session("- **bold** and ***both***");
    s.run("format.clear", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- bold and both");
    assert_eq!(s.tab.sel.focus, s.tab.doc.end());
}

#[test]
fn clear_formatting_leaves_literal_stars_and_code_blocks() {
    let mut s = session("2 * 3 * 4");
    s.run("format.clear", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "2 * 3 * 4");
    let mut s = session("```\n**x**\n```");
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 1}, "focus": {"block": 1, "off": 1}})).unwrap();
    s.run("format.clear", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "```\n**x**\n```");
}

fn type_keys(s: &mut Session, keys: &str) {
    for k in keys.chars() {
        s.run("text.insert", &json!({"text": k.to_string(), "autoPair": true})).unwrap();
    }
}

#[test]
fn typing_a_bracket_closes_it_and_typing_the_closer_steps_over() {
    let mut s = session("");
    type_keys(&mut s, "(a");
    assert_eq!(s.tab.doc.plain_text(), "(a)");
    type_keys(&mut s, ")b");
    assert_eq!(s.tab.doc.plain_text(), "(a)b");
}

#[test]
fn a_wikilink_typed_with_pairing_is_one_link() {
    let mut s = session("");
    type_keys(&mut s, "[[note]]");
    assert_eq!(s.tab.doc.plain_text(), "[[note]]");
    assert_eq!(s.tab.sel.focus, s.tab.doc.end());
}

#[test]
fn backspace_right_after_a_pair_opened_takes_both() {
    let mut s = session("");
    type_keys(&mut s, "(");
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "");
    // Once something was written and removed, the pair is the writer's own.
    type_keys(&mut s, "(x");
    s.run("text.backspace", &json!({})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), ")");
}

#[test]
fn typing_a_mark_over_a_selection_wraps_it_and_twice_makes_bold() {
    let mut s = session("a word");
    s.run("select.text", &json!({"text": "word"})).unwrap();
    type_keys(&mut s, "*");
    assert_eq!(s.tab.doc.plain_text(), "a *word*");
    assert_eq!(s.selected_text(), "word");
    type_keys(&mut s, "*");
    assert_eq!(s.tab.doc.plain_text(), "a **word**");
}

#[test]
fn stars_close_as_bold_and_step_over_at_the_end() {
    let mut s = session("");
    type_keys(&mut s, "**b**c");
    assert_eq!(s.tab.doc.plain_text(), "**b**c");
}

#[test]
fn an_agents_text_is_written_as_given_and_the_settings_turn_pairing_off() {
    let mut s = session("");
    s.run("text.insert", &json!({"text": "("})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "(", "no autoPair: as given");
    let mut s = session("");
    s.run("editor.setAutoPairBrackets", &json!({"value": false})).unwrap();
    type_keys(&mut s, "(");
    assert_eq!(s.tab.doc.plain_text(), "(");
    s.run("editor.setAutoPairMarkdown", &json!({"value": false})).unwrap();
    type_keys(&mut s, "`");
    assert_eq!(s.tab.doc.plain_text(), "(`");
}

#[test]
fn no_markdown_pairing_in_a_code_block_but_brackets_still() {
    let mut s = session("```\n\n```");
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 0}})).unwrap();
    type_keys(&mut s, "`");
    assert_eq!(s.tab.doc.plain_text(), "```\n`\n```");
    type_keys(&mut s, "(");
    assert_eq!(s.tab.doc.plain_text(), "```\n`()\n```");
}

#[test]
fn indent_follows_its_settings() {
    let mut s = session("- a\n- b");
    s.run("editor.setIndentTabs", &json!({"value": false})).unwrap();
    s.run("editor.setIndentWidth", &json!({"width": 2})).unwrap();
    s.run("edit.indent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- a\n  - b");
    s.run("edit.unindent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "- a\n- b");
    assert!(s.run("editor.setIndentWidth", &json!({"width": 0})).is_err());
    assert!(s.run("editor.setIndentWidth", &json!({"width": 99})).is_err());
}

fn caret_at(s: &mut Session, block: usize, off: usize) {
    let p = json!({"block": block, "off": off});
    s.run("select.set", &json!({"anchor": p, "focus": p})).unwrap();
}

#[test]
fn enter_in_a_numbered_list_counts_the_items_after_it_again() {
    let mut s = session("1. a\n2. b\n3. c");
    caret_at(&mut s, 0, 4);
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "1. a\n2. \n3. b\n4. c");
    assert_eq!(s.tab.sel.focus, Pos::new(1, 3));
}

#[test]
fn tens_keep_the_caret_on_its_letter() {
    let mut s = session("9. a\n10. b");
    caret_at(&mut s, 1, 5);
    s.run("edit.deleteLine", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "9. a");
    let mut s = session("9. a\n1. b");
    caret_at(&mut s, 0, 4);
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "9. a\n10. \n11. b");
    assert_eq!(s.tab.sel.focus, Pos::new(1, 4));
}

#[test]
fn indenting_an_item_starts_a_list_and_closes_the_gap() {
    let mut s = session("1. a\n2. b\n3. c");
    caret_at(&mut s, 1, 4);
    s.run("edit.indent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "1. a\n\t1. b\n2. c");
    s.run("edit.unindent", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "1. a\n2. b\n3. c");
}

#[test]
fn deleting_an_item_closes_the_gap_and_sublists_stay_as_they_are() {
    let mut s = session("1. a\n\t1. x\n\t2. y\n2. b\n3. c");
    caret_at(&mut s, 3, 1);
    s.run("edit.deleteLine", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "1. a\n\t1. x\n\t2. y\n2. c");
}

#[test]
fn a_list_keeps_its_first_number_and_a_blank_line_ends_it() {
    let mut s = session("5. a\n6. b\n\n1. other");
    caret_at(&mut s, 0, 4);
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "5. a\n6. \n7. b\n\n1. other");
}

#[test]
fn numbers_typed_by_hand_wait_and_the_setting_turns_it_all_off() {
    let mut s = session("1. a\n");
    s.run("text.insert", &json!({"text": "7. b"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "1. a\n7. b", "typing doesn't renumber");
    let mut s = session("1. a\n2. b");
    s.run("editor.setSmartLists", &json!({"value": false})).unwrap();
    caret_at(&mut s, 0, 4);
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "1. a\n\n2. b", "Enter only breaks the line");
}

/// A URL pasted over text selected on one line makes it a link (Obsidian 1.11); pasted
/// without formatting, over a URL, across lines, in code or with no selection, it is text.
#[test]
fn a_url_pasted_over_a_selection_makes_a_link() {
    let paste = |text: &str, sel: (usize, usize, usize, usize), id: &str, url: &str| {
        let mut s = session(text);
        let p = |b: usize, o: usize| json!({"block": b, "off": o});
        s.run("select.set", &json!({"anchor": p(sel.0, sel.1), "focus": p(sel.2, sel.3)})).unwrap();
        s.run(id, &json!({"text": url})).unwrap();
        s.tab.doc.plain_text()
    };
    let url = "https://example.org/a_(b)";
    assert_eq!(
        paste("see this site", (0, 4, 0, 8), "edit.paste", url),
        "see [this](https://example.org/a_%28b%29) site"
    );
    assert_eq!(paste("a [x] b", (0, 2, 0, 5), "edit.paste", " mailto:me@x.org\n"), "a [\\[x\\]](mailto:me@x.org) b");
    assert_eq!(paste("see this", (0, 4, 0, 8), "edit.pastePlain", url), format!("see {url}"));
    assert_eq!(paste("see this", (0, 4, 0, 4), "edit.paste", url), format!("see {url}this"));
    assert_eq!(paste("ab\ncd", (0, 1, 1, 1), "edit.paste", url), format!("a{url}d"));
    assert_eq!(paste("see https://old.org", (0, 4, 0, 19), "edit.paste", url), format!("see {url}"));
    assert_eq!(paste("```\ncode\n```", (1, 0, 1, 4), "edit.paste", url), format!("```\n{url}\n```"));
    assert_eq!(paste("see this", (0, 4, 0, 8), "edit.paste", "not a url"), "see not a url");
}

#[test]
fn pasted_html_becomes_markdown_unless_told_otherwise() {
    let html = "<p>A <b>bold</b> word</p>";
    let mut s = session("");
    s.run("edit.paste", &json!({"text": "A bold word", "html": html})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "A **bold** word");
    let mut s = session("");
    s.run("edit.pastePlain", &json!({"text": "A bold word", "html": html})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "A bold word");
    let mut s = session("");
    s.run("editor.setConvertHtml", &json!({"value": false})).unwrap();
    s.run("edit.paste", &json!({"text": "A bold word", "html": html})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "A bold word");
}

#[test]
fn html_pasted_in_code_stays_the_text_and_empty_html_falls_back() {
    let mut s = session("```\n\n```");
    caret_at(&mut s, 1, 0);
    s.run("edit.paste", &json!({"text": "a b", "html": "<b>a</b> b"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "```\na b\n```");
    let mut s = session("");
    s.run("edit.paste", &json!({"text": "kept", "html": "<div></div>"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "kept");
}

fn folded_lines(s: &Session) -> Vec<usize> {
    s.tab.doc.blocks.iter().enumerate().filter(|(_, b)| b.folded).map(|(i, _)| i).collect()
}

#[test]
fn a_list_item_with_items_under_it_folds_before_its_heading() {
    let mut s = session("# H\n- a\n\t- b\n- c");
    caret_at(&mut s, 1, 1);
    s.run("format.toggleFold", &json!({})).unwrap();
    assert_eq!(folded_lines(&s), vec![1], "the item, not the heading");
    s.run("format.toggleFold", &json!({})).unwrap();
    assert_eq!(folded_lines(&s), Vec::<usize>::new());
    caret_at(&mut s, 3, 1);
    s.run("format.toggleFold", &json!({})).unwrap();
    assert_eq!(folded_lines(&s), vec![0], "an item with nothing under it: its heading");
}

#[test]
fn fold_all_takes_both_kinds_and_the_settings_open_what_they_turn_off() {
    let mut s = session("# H\n- a\n\t- b");
    s.run("format.foldAll", &json!({})).unwrap();
    assert_eq!(folded_lines(&s), vec![0, 1]);
    s.run("editor.setFolding", &json!({"lists": false})).unwrap();
    assert_eq!(folded_lines(&s), vec![0], "the list opens");
    s.run("format.unfoldAll", &json!({})).unwrap();
    caret_at(&mut s, 1, 1);
    s.run("format.toggleFold", &json!({})).unwrap();
    assert_eq!(folded_lines(&s), vec![0], "lists don't fold: the heading does");
    s.run("format.unfoldAll", &json!({})).unwrap();
    s.run("editor.setFolding", &json!({"headings": false})).unwrap();
    assert!(s.run("format.toggleFold", &json!({})).is_err());
}

#[test]
fn the_arrows_move_the_other_way_in_a_right_to_left_line() {
    // Hebrew "שלום עולם": Left goes on in the text, as it goes left on screen.
    let mut s = session("שלום עולם\nabc");
    caret_at(&mut s, 0, 0);
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(0, "ש".len()));
    s.run("caret.right", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(0, 0));
    s.run("caret.wordLeft", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(0, "שלום".len()), "a word on");
    // A Latin line: as before.
    caret_at(&mut s, 1, 1);
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(1, 0));
}

#[test]
fn a_line_without_a_letter_goes_the_way_of_the_line_before() {
    // Obsidian 1.15.1: digits after a Hebrew line go right to left, the note's first ones
    // left to right; the setting changes no line.
    let mut s = session("123\nשלום\n456\n```\n789\n```");
    caret_at(&mut s, 0, 1);
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(0, 0), "the first lines go left to right");
    caret_at(&mut s, 2, 1);
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(2, 2), "after a Hebrew line: from the right");
    caret_at(&mut s, 4, 1);
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(4, 0), "code goes left to right");
    let r = s.run("editor.setRtl", &json!({"value": true})).unwrap();
    assert_eq!(r["rtl"], json!(true));
    assert!(s.options.rtl);
    caret_at(&mut s, 0, 1);
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(0, 0), "the setting turns no line");
}

/// Obsidian 1.14's coloured highlights, as observed in 1.14.5: the selection or the caret's
/// word wrapped as `==🔵words==`; inside a highlight, another colour takes the emoji's place, a
/// plain one takes the colour, the same colour takes the highlight off.
#[test]
fn a_highlight_takes_a_colour() {
    let mut s = Session::new(Document::from_text("Some words here\nplain ==lit== x\n==🟡warm==").unwrap());
    let line = |s: &Session, n: usize| s.tab.doc.block(n).unwrap().text.clone();
    let select = |s: &mut Session, block: usize, a: usize, b: usize| {
        s.tab.sel = crate::Selection { anchor: Pos::new(block, a), focus: Pos::new(block, b) };
    };
    select(&mut s, 0, 0, 4);
    s.run("format.highlightColor", &json!({"color": "blue"})).unwrap();
    assert_eq!(line(&s, 0), "==🔵Some== words here");
    // The caret in a word, no selection: the word.
    select(&mut s, 0, 17, 17);
    s.run("format.highlightColor", &json!({"color": "green"})).unwrap();
    assert_eq!(line(&s, 0), "==🔵Some== ==🟢words== here");
    assert_eq!(s.tab.sel.focus, Pos::new(0, 23), "the caret stays on its letter");
    // Another colour replaces the emoji; the same one takes the highlight off.
    select(&mut s, 0, 9, 9);
    s.run("format.highlightColor", &json!({"color": "red"})).unwrap();
    assert_eq!(line(&s, 0), "==🔴Some== ==🟢words== here");
    s.run("format.highlightColor", &json!({"color": "red"})).unwrap();
    assert_eq!(line(&s, 0), "Some ==🟢words== here");
    assert_eq!(s.tab.sel.focus, Pos::new(0, 3));
    // A plain highlight takes the colour.
    select(&mut s, 1, 10, 10);
    s.run("format.highlightColor", &json!({"color": "purple"})).unwrap();
    assert_eq!(line(&s, 1), "plain ==🟣lit== x");
    // One step to undo.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(line(&s, 1), "plain ==lit== x");
    // A whole highlight selected, its marks included.
    let end = line(&s, 2).len();
    select(&mut s, 2, 0, end);
    s.run("format.highlightColor", &json!({"color": "yellow"})).unwrap();
    assert_eq!(line(&s, 2), "warm");
    assert!(s.run("format.highlightColor", &json!({"color": "pink"})).is_err());
}

/// A header row typed alone, then Enter at its end, makes a table, as Obsidian does (#35, M21):
/// its delimiter row, an empty row, the caret in its first cell. Within a table, or a line
/// that isn't a row, Enter is Enter.
#[test]
fn enter_after_a_header_row_makes_a_table() {
    let mut s = Session::new(Document::from_text("| Name | Age |").unwrap());
    s.tab.sel = crate::Selection::caret(Pos::new(0, 14));
    let r = s.run("text.enter", &json!({})).unwrap();
    assert_eq!(r["table"], true);
    assert_eq!(s.tab.doc.plain_text(), "| Name | Age |\n| --- | --- |\n|  |  |");
    assert_eq!(s.tab.sel.focus, Pos::new(2, 2));
    s.run("text.insert", &json!({"text": "Ada"})).unwrap();
    assert_eq!(s.tab.doc.block(2).unwrap().text, "| Ada |  |");
    // At the end of a body row, no second delimiter.
    let end = s.tab.doc.block(2).unwrap().text.len();
    s.tab.sel = crate::Selection::caret(Pos::new(2, end));
    let r = s.run("text.enter", &json!({})).unwrap();
    assert!(r.get("table").is_none());
    // Not a row: a plain line break.
    let mut s = Session::new(Document::from_text("a | b").unwrap());
    s.tab.sel = crate::Selection::caret(Pos::new(0, 5));
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a | b\n");
}
