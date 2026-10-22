//! Behaviour parity: what Obsidian 1.8.10 does, observed black-box and written down in
//! docs/behavior-parity.md, pinned here. One test per row of that document; change behaviour,
//! doc and test together. Keys go through the same commands as the keyboard.

use pyrite_model::{BlockKind, Document};
use serde_json::json;

use crate::Session;

fn session(text: &str) -> Session {
    let mut s = Session::new(Document::from_text(text).unwrap());
    s.run("caret.docEnd", &json!({})).unwrap();
    s
}

fn kinds(s: &Session) -> Vec<BlockKind> {
    s.tab.doc.blocks.iter().map(|b| b.kind).collect()
}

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
fn vault_vertical_slice_create_link_save_and_reopen() {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-vault-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;

    // 1. Open vault
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();

    // 2. Create folder
    s.run("vault.newFolder", &json!({"path": "notes"})).unwrap();

    // 3. Create target note and save as markdown
    s.run("file.new", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "# Target Note\nTarget content"})).unwrap();
    s.run("file.save", &json!({"path": "notes/target.md"})).unwrap();

    // 4. Create index note with wikilink
    s.run("file.new", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "# Index Note\nSee "})).unwrap();
    s.run("link.insertWikilink", &json!({"target": "target", "alias": "My Target"})).unwrap();
    s.run("file.save", &json!({"path": "notes/index.md"})).unwrap();

    // 5. Verify on disk content
    let index_file = dir.join("notes/index.md");
    let content = std::fs::read_to_string(&index_file).unwrap();
    assert!(content.contains("# Index Note"));
    assert!(content.contains("[[target|My Target]]"));

    // 6. Re-open index note
    s.run("file.new", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "notes/index.md"})).unwrap();
    assert_eq!(s.tab.doc.title, "index");
    assert!(s.tab.doc.plain_text().contains("[[target|My Target]]"));

    let _ = std::fs::remove_dir_all(&dir);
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
    assert_eq!(s.tab.doc.frontmatter.get("status").map(String::as_str), Some("draft"));

    // 2. Edit property
    s.run("props.editProperty", &json!({"key": "status", "value": "published"})).unwrap();
    assert_eq!(s.tab.doc.frontmatter.get("status").map(String::as_str), Some("published"));

    // 3. Add tag
    s.run("props.addTag", &json!({"tag": "#research"})).unwrap();
    assert_eq!(s.tab.doc.frontmatter.get("tags").map(String::as_str), Some("research"));
    s.run("props.addTag", &json!({"tag": "project"})).unwrap();
    assert_eq!(s.tab.doc.frontmatter.get("tags").map(String::as_str), Some("research, project"));

    // 4. Remove property
    s.run("props.removeProperty", &json!({"key": "status"})).unwrap();
    assert!(!s.tab.doc.frontmatter.contains_key("status"));
}

#[test]
fn search_and_replace_in_file_and_quick_switcher() {
    let mut s = session("Alpha Beta Gamma\nAlpha Delta Epsilon");

    // 1. Find in file
    let res = s.run("find.find", &json!({"query": "Delta"})).unwrap();
    assert_eq!(res.get("count").and_then(serde_json::Value::as_u64), Some(1));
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
fn link_refactor_and_split_and_global_search_and_workspace_commands() {
    let dir = std::env::temp_dir().join(format!("pyrite-refactor-vault-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut s = session("Important insight to extract\nAnother line here");
    s.access = crate::FileAccess::Unrestricted;
    s.vault_root = Some(dir.clone());
    s.tab.path = Some(dir.join("Main.md"));

    // 1. Extract selection to note
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 17}})).unwrap();
    assert_eq!(s.selected_text(), "Important insight");
    s.run("link.extractSelection", &json!({"title": "Insight Note"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "[[Insight Note]] to extract\nAnother line here");

    // 2. Open link in split
    let split_res = s.run("link.openInSplit", &json!({"target": "Insight Note"})).unwrap();
    assert_eq!(split_res.get("split").and_then(serde_json::Value::as_bool), Some(true));
    assert_eq!(s.panes().pane_count(), 2);
    assert!(s.tab.path.as_ref().is_some_and(|p| p.ends_with("Insight Note.md")), "in the new pane");
    // Open already: it shows where it is, no empty pane is left.
    s.run("workspace.focusOtherPane", &json!({})).unwrap();
    s.run("link.openInSplit", &json!({"target": "Insight Note"})).unwrap();
    assert_eq!(s.panes().pane_count(), 2);
    s.run("workspace.unsplit", &json!({})).unwrap();

    // 3. Global vault search
    let global_res = s.run("search.global", &json!({"query": "Insight"})).unwrap();
    assert!(global_res.get("count").and_then(serde_json::Value::as_u64).unwrap_or(0) >= 1);

    // 4. Reveal in navigation & show in system explorer
    let rev = s.run("file.revealInNavigation", &json!({})).unwrap();
    assert!(rev.get("revealed").is_some());
    let exp = s.run("file.showInSystemExplorer", &json!({})).unwrap();
    assert!(exp.get("folder").is_some());

    // 5. Command palette programmatic query
    let pal = s.run("workspace.commandPalette", &json!({"query": "extract"})).unwrap();
    assert_eq!(pal.get("count").and_then(serde_json::Value::as_u64), Some(1));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn typing_markdown_at_a_line_start_changes_its_kind() {
    let mut s = session("");
    s.run("text.insert", &json!({"text": "## Plan"})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading2]);
    s.run("caret.lineStart", &json!({})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading1]);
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

/// BUGS.md: Replace run without parameters (from the command palette) must not delete the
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
fn follow_link_uses_the_link_at_the_position_and_resolves_in_the_vault() {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-follow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("deep/er")).unwrap();
    std::fs::write(dir.join("deep/er/Target.md"), "# Target\n").unwrap();
    std::fs::write(dir.join("Other.md"), "other\n").unwrap();
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("text.insert", &json!({"text": "[[Other]] and [[Target#Part|t]] and https://x.org"})).unwrap();
    // An unsaved new note is never dropped by following a link.
    assert!(s.run("link.followLink", &json!({"at": {"block": 0, "off": 20}})).is_err());
    s.run("file.save", &json!({"path": "Index.md"})).unwrap();
    s.run("text.insert", &json!({"text": " edited"})).unwrap();
    let ext = s.run("link.followLink", &json!({"at": {"block": 0, "off": 45}})).unwrap();
    assert_eq!(ext["external"], json!("https://x.org"));
    let r = s.run("link.followLink", &json!({"at": {"block": 0, "off": 20}})).unwrap();
    assert_eq!(r["opened"], json!("deep/er/Target.md"));
    assert_eq!(r["anchor"], json!("#Part"));
    assert_eq!(s.tab.doc.plain_text(), "# Target");
    // The note it left was saved first, and opening is no edit.
    assert!(std::fs::read_to_string(dir.join("Index.md")).unwrap().ends_with(" edited\n"));
    assert!(!s.tab.dirty && !s.can_undo());
    // Its links are indexed: Target has a backlink from Index.
    let b = s.run("link.showBacklinks", &json!({})).unwrap();
    assert_eq!(b["backlinks"], json!(["Index.md"]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The appearance is saved in the vault (`.pyrite/`) and comes back when the vault opens.
#[test]
fn appearance_settings_are_saved_in_the_vault() {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-appearance-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let open = |s: &mut Session| s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();

    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    open(&mut s);
    let r = s.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
    assert_eq!(r["settings"]["saved"], json!(true));
    s.run("appearance.setTheme", &json!({"css": "h1 { color: #123456 }", "name": "my/theme"})).unwrap();
    s.run("appearance.addSnippet", &json!({"name": "wide", "css": "editor { max-width: none }"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "source"})).unwrap();
    s.run("appearance.setAccentColor", &json!({"color": "#8a4fff"})).unwrap();
    s.run("appearance.setFontSize", &json!({"size": 18})).unwrap();
    s.run("appearance.setFont", &json!({"role": "monospace", "family": "Liberation Mono"})).unwrap();
    assert!(dir.join(".pyrite/themes/my-theme.css").exists());
    assert!(dir.join(".pyrite/snippets/wide.css").exists());

    let mut t = Session::new(Document::new());
    t.access = crate::FileAccess::Unrestricted;
    let r = t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(r["appearance"]["loaded"], json!(true), "{r}");
    let st = t.run("appearance.state", &json!({})).unwrap();
    assert_eq!(
        (st["scheme"].clone(), st["mode"].clone(), st["theme"].clone()),
        (json!("dark"), json!("source"), json!("my-theme"))
    );
    assert_eq!(st["snippets"], json!(["wide"]));
    let h1 = t.run("appearance.inspect", &json!({"path": "editor > h1"})).unwrap();
    assert_eq!(h1["color"], json!("#123456"));
    assert_eq!(
        st["settings"],
        json!({"accent": "#8a4fff", "fontSize": 18.0, "fonts": {"interface": null, "text": null, "monospace": "Liberation Mono"}})
    );
    // A hand-edited settings file is checked like a command's parameters.
    let file = dir.join(".pyrite/appearance.json");
    std::fs::write(
        &file,
        r#"{"accent": "nope", "fontSize": 900, "fontText": "a\"b", "fontInterface": "Liberation Sans"}"#,
    )
    .unwrap();
    let r = t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(r["appearance"]["problems"].as_array().map(Vec::len), Some(2), "{r}");
    let st = t.run("appearance.state", &json!({})).unwrap();
    assert_eq!(
        st["settings"],
        json!({"accent": null, "fontSize": null, "fonts": {"interface": "Liberation Sans", "text": null, "monospace": null}})
    );
    // The settings folder is not part of the vault's notes.
    assert!(!r["tree"].to_string().contains(".pyrite"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An agent confined without write access still changes the appearance; it just isn't saved.
#[test]
fn appearance_changes_apply_even_when_they_cannot_be_saved() {
    let mut s = session("x");
    s.access = crate::FileAccess::deny_all();
    s.vault_root = Some(std::env::temp_dir());
    let r = s.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
    assert_eq!(r["settings"]["saved"], json!(false));
    assert_eq!(s.run("appearance.state", &json!({})).unwrap()["scheme"], json!("dark"));
}

fn temp_vault(name: &str) -> (std::path::PathBuf, Session) {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("notes")).unwrap();
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

/// With a vault, New Note creates `Untitled.md` (then `Untitled 1.md`) and opens it.
#[test]
fn new_note_creates_an_untitled_file_in_the_vault() {
    let (dir, mut s) = temp_vault("newnote");
    let r = s.run("file.new", &json!({})).unwrap();
    assert_eq!(r["created"], json!("Untitled.md"));
    s.run("text.insert", &json!({"text": "first"})).unwrap();
    let r = s.run("file.new", &json!({"folder": "notes"})).unwrap();
    assert_eq!(r["created"], json!("notes/Untitled.md"));
    // The first note was saved when the second was created (as typed: no final newline added).
    assert_eq!(std::fs::read_to_string(dir.join("Untitled.md")).unwrap(), "first");
    s.run("file.new", &json!({"folder": "notes"})).unwrap();
    assert!(dir.join("notes/Untitled 1.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Deleting a vault note moves it to `.trash/` (recoverable), outside the index.
#[test]
fn deleting_a_note_moves_it_to_the_vault_trash() {
    let (dir, mut s) = temp_vault("trash");
    std::fs::write(dir.join("Gone.md"), "bye").unwrap();
    std::fs::write(dir.join("Keeper.md"), "[[Gone]]").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(s.run("link.showBacklinks", &json!({"path": "Gone.md"})).unwrap()["backlinks"], json!(["Keeper.md"]));
    s.run("file.delete", &json!({"path": "Gone.md"})).unwrap();
    assert!(!dir.join("Gone.md").exists());
    assert_eq!(std::fs::read_to_string(dir.join(".trash/Gone.md")).unwrap(), "bye");
    std::fs::write(dir.join("Gone.md"), "again").unwrap();
    s.run("file.delete", &json!({"path": "Gone.md"})).unwrap();
    assert!(dir.join(".trash/Gone 1.md").exists());
    // Outside a vault, deleting for good must be asked for.
    let mut t = session("x");
    t.access = crate::FileAccess::Unrestricted;
    let f = dir.join("outside.txt");
    std::fs::write(&f, "x").unwrap();
    assert!(t.run("file.delete", &json!({"path": f.to_str().unwrap()})).is_err());
    assert!(f.exists());
    let _ = std::fs::remove_dir_all(&dir);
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

#[test]
fn the_daily_note_is_created_once_then_opened() {
    let (dir, mut s) = temp_vault("daily");
    let r = s.run("tools.openDailyNote", &json!({"date": "2026-10-20"})).unwrap();
    assert_eq!(r["created"], json!(true));
    assert!(s.tab.path.as_ref().is_some_and(|p| p.ends_with("2026-10-20.md")));
    let r = s.run("tools.openDailyNote", &json!({"date": "2026-10-20"})).unwrap();
    assert_eq!(r["created"], json!(false));
    assert!(s.run("tools.openDailyNote", &json!({"date": "20-10-2026"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn browse_lists_folders_and_sidebars_toggle() {
    let (dir, mut s) = temp_vault("browse");
    std::fs::create_dir_all(dir.join(".hidden")).unwrap();
    let r = s.run("vault.browse", &json!({})).unwrap();
    let names: Vec<String> =
        r["folders"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, vec!["notes"]);
    s.run("workspace.toggleLeftSidebar", &json!({})).unwrap();
    assert!(!s.workspace.left_sidebar && s.workspace.right_sidebar);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The themes compiled into Pyrite are chosen by name, switch to their scheme, and are saved
/// in the vault by name only (no copy of their CSS).
#[test]
fn builtin_themes_are_chosen_by_name_and_saved_by_name() {
    let (dir, mut s) = temp_vault("builtin-theme");
    let list = s.run("appearance.listThemes", &json!({})).unwrap();
    let names: Vec<&str> = list["builtin"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert_eq!(names, vec!["nocturne", "ember"]);
    let background =
        |s: &mut Session| s.run("appearance.inspect", &json!({"path": "app"})).unwrap()["background"].clone();
    let default_dark = {
        s.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
        let b = background(&mut s);
        s.run("appearance.setScheme", &json!({"scheme": "light"})).unwrap();
        b
    };
    let r = s.run("appearance.setTheme", &json!({"builtin": "Ember"})).unwrap();
    assert_eq!(
        (r["theme"].clone(), r["scheme"].clone(), r["settings"]["saved"].clone()),
        (json!("ember"), json!("dark"), json!(true))
    );
    let ember = background(&mut s);
    assert_ne!(ember, default_dark);
    s.run("appearance.setTheme", &json!({"builtin": "nocturne"})).unwrap();
    assert_ne!(background(&mut s), ember);
    assert!(
        !dir.join(".pyrite/themes").exists() || std::fs::read_dir(dir.join(".pyrite/themes")).unwrap().next().is_none()
    );
    assert!(s.run("appearance.setTheme", &json!({"builtin": "solarized"})).is_err());
    assert!(s.run("appearance.setTheme", &json!({"builtin": "ember", "css": "p {}"})).is_err());

    let mut t = Session::new(Document::new());
    t.access = crate::FileAccess::Unrestricted;
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let st = t.run("appearance.state", &json!({})).unwrap();
    assert_eq!(
        (st["theme"].clone(), st["builtinTheme"].clone(), st["scheme"].clone()),
        (json!("nocturne"), json!(true), json!("dark"))
    );
    assert_eq!(
        t.run("appearance.listThemes", &json!({})).unwrap()["current"],
        json!({"name": "nocturne", "builtin": true})
    );
    let _ = std::fs::remove_dir_all(&dir);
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

/// Following a link to a note that doesn't exist creates it (empty) and opens it: in the
/// folder for new notes (the vault root), or at the link's own path when it names folders.
#[test]
fn following_an_unresolved_link_creates_the_note() {
    let (dir, mut s) = temp_vault("unresolved");
    s.run("text.insert", &json!({"text": "[[Fresh idea]] and [[plans/Q4#Goals]]"})).unwrap();
    s.run("file.save", &json!({"path": "notes/Index.md"})).unwrap();
    let r = s.run("link.followLink", &json!({"at": {"block": 0, "off": 3}})).unwrap();
    assert_eq!(r["created"], json!("Fresh idea.md"));
    assert_eq!(r["opened"], json!("Fresh idea.md"));
    assert_eq!(std::fs::read_to_string(dir.join("Fresh idea.md")).unwrap(), "");
    assert!(s.tab.path.as_deref().is_some_and(|p| p.ends_with("Fresh idea.md")) && !s.tab.dirty);
    // The link that pointed nowhere now resolves: Index is a backlink of the new note.
    let b = s.run("link.showBacklinks", &json!({})).unwrap();
    assert_eq!(b["backlinks"], json!(["notes/Index.md"]));
    // A path link creates its folders; the anchor is kept.
    s.run("file.open", &json!({"path": "notes/Index.md"})).unwrap();
    let r = s.run("link.followLink", &json!({"at": {"block": 0, "off": 25}})).unwrap();
    assert_eq!(r["created"], json!("plans/Q4.md"));
    assert_eq!(r["anchor"], json!("#Goals"));
    assert!(dir.join("plans/Q4.md").exists());
    // Following again opens it; nothing new is created.
    s.run("file.open", &json!({"path": "notes/Index.md"})).unwrap();
    let r = s.run("link.followLink", &json!({"at": {"block": 0, "off": 3}})).unwrap();
    assert_eq!(r["created"], json!(null));
    assert_eq!(r["opened"], json!("Fresh idea.md"));
    // A link outside the vault is refused, nothing is written.
    assert!(s.run("link.followLink", &json!({"target": "../escape"})).is_err());
    assert!(!dir.parent().unwrap().join("escape.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

fn tab_titles(s: &Session) -> Vec<String> {
    s.tabs().into_iter().map(|t| t.title).collect()
}

/// Tabs: `newTab` opens a note after the active tab; each tab keeps its note, caret and undo
/// history; switching saves the note left (Obsidian saves as you type).
#[test]
fn tabs_keep_their_note_selection_and_history() {
    let (dir, mut s) = temp_vault("tabs");
    std::fs::write(dir.join("A.md"), "alpha").unwrap();
    std::fs::write(dir.join("B.md"), "beta").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(tab_titles(&s), ["New tab"]);
    assert!(s.tab_is_empty());
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    let r = s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    assert_eq!(r["tab"], json!(1));
    assert_eq!(tab_titles(&s), ["A", "B"]);
    // A was saved when it was left.
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "alpha!");
    assert!(!s.can_undo(), "B has its own, empty history");
    s.run("workspace.prevTab", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "alpha!");
    assert_eq!(s.tab.sel.focus, pyrite_model::Pos::new(0, 6));
    assert!(s.can_undo() && !s.tab.dirty);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "alpha");
    // Next wraps around; Go to Tab by index or the last one.
    s.run("workspace.nextTab", &json!({})).unwrap();
    assert_eq!(s.active_tab(), 1);
    s.run("workspace.nextTab", &json!({})).unwrap();
    assert_eq!(s.active_tab(), 0);
    s.run("workspace.goToTab", &json!({"last": true})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "beta");
    assert!(s.run("workspace.goToTab", &json!({"index": 2})).is_err());
    // A note open in another tab: opening it activates that tab, no second copy.
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    assert_eq!((s.active_tab(), s.tab_count()), (0, 2));
    s.run("file.open", &json!({"path": "A.md", "newTab": true})).unwrap();
    assert_eq!(s.tab_count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Closing a tab saves its note and activates the tab on its right (else its left); the last
/// tab becomes a new, empty one. Reopen Closed Tab brings the note back in a new tab.
#[test]
fn closing_tabs_saves_and_can_be_undone() {
    let (dir, mut s) = temp_vault("closetabs");
    for n in ["A", "B", "C"] {
        std::fs::write(dir.join(format!("{n}.md")), n).unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    s.run("file.open", &json!({"path": "C.md", "newTab": true})).unwrap();
    s.run("workspace.goToTab", &json!({"index": 1})).unwrap();
    s.run("text.insert", &json!({"text": "b"})).unwrap();
    s.run("workspace.closeTab", &json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("B.md")).unwrap(), "bB");
    assert_eq!(tab_titles(&s), ["A", "C"]);
    assert_eq!(s.tab.doc.plain_text(), "C");
    s.run("workspace.closeTab", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "A", "no tab on the right: the left one");
    // A tab other than the active one, by index.
    s.run("workspace.newTab", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["A", "New tab"]);
    s.run("workspace.closeTab", &json!({"index": 0})).unwrap();
    assert_eq!((tab_titles(&s), s.active_tab()), (vec!["New tab".to_string()], 0));
    s.run("workspace.closeTab", &json!({})).unwrap();
    assert!(s.tab_is_empty() && s.tab_count() == 1);
    // Reopen: the most recently closed first (A, then C).
    s.run("workspace.reopenClosedTab", &json!({})).unwrap();
    s.run("workspace.reopenClosedTab", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["New tab", "A", "C"]);
    s.run("workspace.closeOtherTabs", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["C"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A new note without a file is never lost by tabs: it waits, unsaved, in its tab, and closing
/// it needs `discard`.
#[test]
fn an_unsaved_new_note_survives_tab_changes() {
    let (dir, mut s) = temp_vault("unsavedtab");
    std::fs::write(dir.join("A.md"), "a").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("text.insert", &json!({"text": "draft"})).unwrap();
    s.run("file.open", &json!({"path": "A.md", "newTab": true})).unwrap();
    assert!(s.run("workspace.closeTab", &json!({"index": 0})).is_err());
    assert!(s.run("workspace.closeOtherTabs", &json!({})).is_err());
    s.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "draft");
    assert!(s.tab.dirty && s.can_undo());
    assert!(s.run("workspace.closeTab", &json!({})).is_err());
    s.run("workspace.closeTab", &json!({"discard": true})).unwrap();
    assert_eq!(tab_titles(&s), ["A"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Renaming or moving a note renames its tab; deleting it closes its tab.
#[test]
fn tabs_follow_renamed_and_deleted_notes() {
    let (dir, mut s) = temp_vault("tabfiles");
    std::fs::write(dir.join("notes/A.md"), "a").unwrap();
    std::fs::write(dir.join("B.md"), "b").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "notes/A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    s.run("file.rename", &json!({"from": "notes", "to": "archive"})).unwrap();
    s.run("file.rename", &json!({"from": "B.md", "to": "Beta.md"})).unwrap();
    assert_eq!(tab_titles(&s), ["A", "Beta"]);
    assert!(s.tabs()[0].path.as_deref().is_some_and(|p| p.ends_with("archive/A.md")));
    s.run("workspace.prevTab", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a");
    // Deleting the active note closes its tab; deleting another tab's note closes that one.
    s.run("file.delete", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["Beta"]);
    assert!(!s.tab.dirty && s.tab.path.as_deref().is_some_and(|p| p.ends_with("Beta.md")));
    s.run("workspace.newTab", &json!({})).unwrap();
    s.run("file.delete", &json!({"path": "Beta.md"})).unwrap();
    assert_eq!(tab_titles(&s), ["New tab"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mod+click on a link (`newTab`) opens its note in a new tab, created if it doesn't exist.
#[test]
fn a_link_opens_in_a_new_tab() {
    let (dir, mut s) = temp_vault("linktab");
    s.run("text.insert", &json!({"text": "[[Next]]"})).unwrap();
    s.run("file.save", &json!({"path": "Start.md"})).unwrap();
    let r = s.run("link.followLink", &json!({"at": {"block": 0, "off": 3}, "newTab": true})).unwrap();
    assert_eq!(r["created"], json!("Next.md"));
    assert_eq!(tab_titles(&s), ["Start", "Next"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Close Other Tabs from a tab's menu keeps that tab, whichever is active.
#[test]
fn close_other_tabs_keeps_the_tab_asked_for() {
    let (dir, mut s) = temp_vault("closeothers");
    for n in ["A", "B", "C"] {
        std::fs::write(dir.join(format!("{n}.md")), n).unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    s.run("file.open", &json!({"path": "C.md", "newTab": true})).unwrap();
    s.run("workspace.closeOtherTabs", &json!({"index": 1})).unwrap();
    assert_eq!(tab_titles(&s), ["B"]);
    assert_eq!(s.tab.doc.plain_text(), "B");
    assert!(s.run("workspace.closeOtherTabs", &json!({"index": 3})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The settings are data: every setting names a command, and every value it offers is
/// accepted by that command; the formatting bar's setting is saved in the vault.
#[test]
fn every_setting_is_a_command_that_accepts_its_values() {
    let (dir, mut s) = temp_vault("settings");
    let desc = s.run("workspace.openSettings", &json!({})).unwrap();
    let mut count = 0;
    for sec in desc["sections"].as_array().unwrap() {
        for set in sec["settings"].as_array().unwrap() {
            let cmd = set["command"].as_str().unwrap();
            assert!(s.registry().get(cmd).is_some(), "{cmd}");
            let param = set["param"].as_str().unwrap_or("");
            let tries: Vec<serde_json::Value> = match set["kind"].as_str().unwrap() {
                "toggle" => vec![json!({ param: false }), json!({ param: true })],
                "choice" => set["options"].as_array().unwrap().iter().map(|o| o["params"].clone()).collect(),
                "color" => vec![json!({ param: "#aa3355" }), json!({})],
                "number" if set["reset"] == json!(true) => {
                    vec![json!({ param: set["max"] }), json!({ param: set["min"] }), json!({})]
                }
                "number" => vec![json!({ param: set["max"] }), json!({ param: set["min"] })],
                "text" => vec![json!({ param: "Notes/Sub" }), json!({ param: "" })],
                k => panic!("unknown kind {k}"),
            };
            for t in tries {
                s.run(cmd, &t).unwrap_or_else(|e| panic!("{cmd} {t}: {e}"));
                count += 1;
            }
        }
    }
    assert!(count >= 10);
    // The formatting bar: off, saved, restored when the vault opens again.
    s.run("appearance.toggleFormatBar", &json!({})).unwrap();
    assert!(!s.appearance.format_bar);
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(!t.appearance.format_bar);
    let desc = t.run("workspace.openSettings", &json!({})).unwrap();
    let editor = desc["sections"].as_array().unwrap().iter().find(|s| s["id"] == "editor").unwrap();
    assert_eq!(editor["settings"][1]["value"], json!(false));
    // The options of files and templates too.
    s.run("files.setNewNoteFolder", &json!({"folder": "/Inbox/"})).unwrap();
    s.run("files.setUpdateLinks", &json!({"value": false})).unwrap();
    s.run("templates.setDateFormat", &json!({"format": "DD/MM/YYYY"})).unwrap();
    assert!(s.run("files.setNewNoteFolder", &json!({"folder": "../out"})).is_err());
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.options.new_note_folder, "Inbox");
    assert_eq!(t.options.new_note_location, crate::options::NewNoteLocation::Folder);
    assert!(!t.options.update_links);
    assert_eq!(t.options.date_format, "DD/MM/YYYY");
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Default location for new notes": New Note and links to missing notes create their note
/// in the vault's root, the open note's folder, or a chosen folder (created if needed).
#[test]
fn new_notes_go_where_the_setting_says() {
    let (dir, mut s) = temp_vault("newnotes-location");
    std::fs::create_dir_all(dir.join("projects/deep")).unwrap();
    std::fs::write(dir.join("projects/plan.md"), "see [[Missing]]\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "projects/plan.md"})).unwrap();

    s.run("files.setNewNoteLocation", &json!({"location": "current"})).unwrap();
    let r = s.run("file.new", &json!({})).unwrap();
    assert_eq!(r["created"], json!("projects/Untitled.md"));

    s.run("files.setNewNoteFolder", &json!({"folder": "Inbox"})).unwrap();
    let r = s.run("file.new", &json!({})).unwrap();
    assert_eq!(r["created"], json!("Inbox/Untitled.md"));
    let r = s.run("file.new", &json!({"folder": ""})).unwrap();
    assert_eq!(r["created"], json!("Untitled.md"), "an explicit folder wins");

    s.run("file.open", &json!({"path": "projects/plan.md"})).unwrap();
    s.run("link.followLink", &json!({"target": "Missing"})).unwrap();
    assert!(dir.join("Inbox/Missing.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Renaming a note rewrites the links to it, byte for byte elsewhere; the notes open in tabs
/// show the new text; the backlinks follow.
#[test]
fn renaming_a_note_updates_the_links_to_it() {
    let (dir, mut s) = temp_vault("relink");
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    std::fs::write(dir.join("B.md"), "see [[A]], [[ A#Sec | alias ]] and ![[A]]\r\nnot [[Other]]\r\n").unwrap();
    std::fs::write(dir.join("notes/C.md"), "---\nup: \"[[A]]\"\n---\n[[A.md]]\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    s.run("file.open", &json!({"path": "notes/C.md", "newTab": true})).unwrap();
    s.run("file.open", &json!({"path": "A.md", "newTab": true})).unwrap();

    let r = s.run("file.rename", &json!({"to": "Renamed.md"})).unwrap();
    assert_eq!(r["linksUpdated"]["notes"], json!(2));
    assert_eq!(r["linksUpdated"]["links"], json!(5));
    let b = std::fs::read_to_string(dir.join("B.md")).unwrap();
    assert_eq!(b, "see [[Renamed]], [[ Renamed#Sec | alias ]] and ![[Renamed]]\r\nnot [[Other]]\r\n");
    let c = std::fs::read_to_string(dir.join("notes/C.md")).unwrap();
    assert_eq!(c, "---\nup: \"[[Renamed]]\"\n---\n[[Renamed]]\n");
    // The tab of B shows its new text.
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    assert!(s.tab.doc.plain_text().starts_with("see [[Renamed]]"), "{}", s.tab.doc.plain_text());
    let back = s.run("link.showBacklinks", &json!({"path": "Renamed.md"})).unwrap();
    assert_eq!(back["backlinks"].as_array().map(Vec::len), Some(2), "{back}");

    // Off: the links stay.
    s.run("files.setUpdateLinks", &json!({"value": false})).unwrap();
    s.run("file.rename", &json!({"from": "Renamed.md", "to": "Again.md"})).unwrap();
    assert!(std::fs::read_to_string(dir.join("B.md")).unwrap().contains("[[Renamed]]"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Add link with nothing selected writes `[[]]` with the caret inside (the suggestions open
/// there); Add external link leaves the caret where the address goes.
#[test]
fn links_without_a_target_leave_the_caret_where_it_goes() {
    let mut s = Session::new(Document::new());
    s.run("text.insert", &json!({"text": "see "})).unwrap();
    s.run("link.insertWikilink", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Note"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "see [[Note]]");
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " and site"})).unwrap();
    s.run("select.text", &json!({"text": "site"})).unwrap();
    s.run("link.insertMarkdownLink", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "https://x.org"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "see [[Note]] and [site](https://x.org)");
}

/// BUGS.md « Renommer la note ouverte la marque modifiée » : renaming is no edit of the text
/// (no modified mark, no undo step), and undoing an earlier edit keeps the new name.
#[test]
fn renaming_the_open_note_is_not_an_edit() {
    let (dir, mut s) = temp_vault("rename-clean");
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.rename", &json!({"to": "B.md"})).unwrap();
    assert_eq!(s.tab.doc.title, "B");
    assert!(!s.tab.dirty);
    assert!(!s.can_undo(), "{:?}", s.undo_labels());
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.run("file.rename", &json!({"to": "C.md"})).unwrap();
    assert_eq!(s.undo_labels().len(), 1, "{:?}", s.undo_labels());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.title, "C");
    assert_eq!(s.tab.doc.plain_text(), "# A");
    s.run("edit.redo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.title, "C");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Moving a folder moves its notes: path links follow, name links stay while the name is
/// unique, and become paths when it no longer is; the index follows the folder.
#[test]
fn moving_a_folder_updates_the_links_into_it() {
    let (dir, mut s) = temp_vault("relink-folder");
    std::fs::create_dir_all(dir.join("archive")).unwrap();
    std::fs::write(dir.join("notes/D.md"), "# D\n").unwrap();
    std::fs::write(dir.join("notes/Plan.md"), "# Plan\n").unwrap();
    std::fs::write(dir.join("index.md"), "[[notes/D]] [[D]] [[Plan]]\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let r = s.run("vault.moveFile", &json!({"from": "notes", "to": "archive/notes"})).unwrap();
    assert_eq!(r["linksUpdated"]["links"], json!(1), "{r}");
    assert_eq!(std::fs::read_to_string(dir.join("index.md")).unwrap(), "[[archive/notes/D]] [[D]] [[Plan]]\n");
    let back = s.run("link.showBacklinks", &json!({"path": "archive/notes/D.md"})).unwrap();
    assert_eq!(back["backlinks"].as_array().map(Vec::len), Some(1), "{back}");

    // Another `Plan` nearer the root: the moved one is named by its path.
    std::fs::write(dir.join("Plan.md"), "# other\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    std::fs::write(dir.join("index.md"), "[[archive/notes/Plan]]\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("vault.moveFile", &json!({"from": "archive/notes/Plan.md", "to": "Kept.md"})).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("index.md")).unwrap(), "[[Kept]]\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Markdown links `[text](path.md)` are links: they count as backlinks and are rewritten on a
/// rename or a move, keeping their spelling (relative, from the root, a name; `.md` or not;
/// `%20` or `<…>`). A moved note's relative links still lead where they did.
#[test]
fn markdown_links_follow_renames_and_moves() {
    let (dir, mut s) = temp_vault("relink-md");
    std::fs::create_dir_all(dir.join("projects/deep")).unwrap();
    std::fs::write(dir.join("notes/Target note.md"), "# T\n").unwrap();
    std::fs::write(dir.join("notes/Near.md"), "[t](Target%20note.md) [up](../Home.md)\n").unwrap();
    std::fs::write(
        dir.join("Home.md"),
        "[a](notes/Target%20note.md#Sec) [b](</notes/Target note>) [w](https://x.y/notes/Target%20note.md)\n",
    )
    .unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let back = s.run("link.showBacklinks", &json!({"path": "notes/Target note.md"})).unwrap();
    assert_eq!(back["backlinks"].as_array().map(Vec::len), Some(2), "{back}");

    let r = s.run("file.rename", &json!({"from": "notes/Target note.md", "to": "notes/Goal.md"})).unwrap();
    assert_eq!(r["linksUpdated"]["links"], json!(3), "{r}");
    assert_eq!(
        std::fs::read_to_string(dir.join("Home.md")).unwrap(),
        "[a](notes/Goal.md#Sec) [b](</notes/Goal>) [w](https://x.y/notes/Target%20note.md)\n"
    );
    assert_eq!(std::fs::read_to_string(dir.join("notes/Near.md")).unwrap(), "[t](Goal.md) [up](../Home.md)\n");

    // Moving Near into another folder: its relative links are rewritten from there.
    s.run("vault.moveFile", &json!({"from": "notes/Near.md", "to": "projects/deep/Near.md"})).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("projects/deep/Near.md")).unwrap(),
        "[t](../../notes/Goal.md) [up](../../Home.md)\n"
    );
    let back = s.run("link.showBacklinks", &json!({"path": "Home.md"})).unwrap();
    assert_eq!(back["backlinks"].as_array().map(Vec::len), Some(1), "{back}");
    // Following one opens the note it leads to, from the note's folder.
    s.run("file.open", &json!({"path": "projects/deep/Near.md"})).unwrap();
    let r = s.run("link.followLink", &json!({"at": {"block": 0, "off": 2}})).unwrap();
    assert_eq!(r["opened"], json!("notes/Goal.md"), "{r}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The backlinks pane's mentions: linked ones with their lines, unlinked ones (the name or an
/// alias as a word, outside links and code); Link turns one into a link, in a closed note's
/// file or through the editor for the open note. Outgoing links list resolved and unresolved
/// targets, and the notes named without a link.
#[test]
fn mentions_linked_unlinked_and_outgoing() {
    let (dir, mut s) = temp_vault("mentions");
    std::fs::write(dir.join("Rust lang.md"), "---\naliases: [Rust]\n---\n# R\nsee [[Ghost]] and Coffee\n").unwrap();
    std::fs::write(dir.join("Coffee.md"), "I like rust lang.\nAlso [[Rust lang]] here.\n").unwrap();
    std::fs::write(dir.join("Other.md"), "Rust, and `Rust lang` in code, and rusty.\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let m = s.run("link.mentions", &json!({"path": "Rust lang.md"})).unwrap();
    assert_eq!(
        m["linked"],
        json!([{"path": "Coffee.md", "lines": [{"block": 1, "text": "Also [[Rust lang]] here."}]}])
    );
    assert_eq!(
        m["unlinked"],
        json!([{"path": "Other.md", "lines": [{"block": 0, "off": 0, "len": 4, "text": "Rust, and `Rust lang` in code, and rusty."}]}]),
        "{m}"
    );

    // Link the mention in a closed note: its file changes, the backlink appears.
    s.run("link.linkMention", &json!({"path": "Other.md", "block": 0, "off": 0, "len": 4, "target": "Rust lang.md"}))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("Other.md")).unwrap(),
        "[[Rust lang|Rust]], and `Rust lang` in code, and rusty.\n"
    );
    assert_eq!(s.graph.backlinks(&pyrite_model::VaultPath::new("Rust lang.md").unwrap()).len(), 2);

    // In the open note: through the editor, one undo step.
    s.run("file.open", &json!({"path": "Rust lang.md"})).unwrap();
    let o = s.run("link.outgoing", &json!({})).unwrap();
    assert_eq!(o["links"], json!([{"target": "Ghost", "resolved": null}]));
    let mention = &o["mentions"][0];
    assert_eq!(mention["path"], json!("Coffee.md"), "{o}");
    let at = json!({"path": "Rust lang.md", "block": mention["block"], "off": mention["off"], "len": mention["len"], "target": "Coffee.md"});
    s.run("link.linkMention", &at).unwrap();
    assert!(s.tab.doc.plain_text().contains("and [[Coffee]]"), "{}", s.tab.doc.plain_text());
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.tab.doc.plain_text().contains("and Coffee"));
    assert!(s.run("link.linkMention", &json!({"path": "Other.md", "block": 99, "off": 0, "len": 4})).is_err());
    s.run("workspace.showOutgoing", &json!({})).unwrap();
    assert_eq!(s.workspace.right_view, crate::RightView::Outgoing);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bookmarks: a note (toggled), a heading, a folder, a search; listed in order, renamed,
/// reordered, opened; saved in `.pyrite/bookmarks.json`; a moved note's bookmark follows it.
/// A vault from Obsidian brings its list (read, never written). Random note: never the open
/// one, the same seed the same note.
#[test]
fn bookmarks_and_random_note() {
    let (dir, mut s) = temp_vault("bookmarks");
    std::fs::create_dir_all(dir.join(".obsidian")).unwrap();
    std::fs::write(
        dir.join(".obsidian/bookmarks.json"),
        r#"{"items":[{"type":"group","title":"G","items":[{"type":"file","path":"A.md"}]}]}"#,
    )
    .unwrap();
    std::fs::write(dir.join("A.md"), "# A\n## Part\ntext\n").unwrap();
    std::fs::write(dir.join("B.md"), "b\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let l = s.run("bookmark.list", &json!({})).unwrap();
    assert_eq!(l["items"][0]["label"], json!("A"), "the vault's Obsidian list is read");

    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    assert_eq!(s.run("bookmark.toggleFile", &json!({})).unwrap()["bookmarked"], json!(true));
    s.run("bookmark.toggleFile", &json!({"path": "A.md", "heading": "Part"})).unwrap();
    s.run("bookmark.addFolder", &json!({"path": "notes"})).unwrap();
    s.run("bookmark.addSearch", &json!({"query": "tag:#x", "title": "Tagged"})).unwrap();
    let l = s.run("bookmark.list", &json!({})).unwrap();
    let labels: Vec<&str> = l["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap()).collect();
    assert_eq!(labels, vec!["A", "B", "A#Part", "notes", "Tagged"]);
    assert!(std::fs::read_to_string(dir.join(".pyrite/bookmarks.json")).unwrap().contains("\"subpath\": \"#Part\""));
    assert!(!std::fs::read_to_string(dir.join(".obsidian/bookmarks.json")).unwrap().contains("B.md"), "never written");

    s.run("bookmark.move", &json!({"from": 4, "to": 0})).unwrap();
    s.run("bookmark.rename", &json!({"index": 0, "title": "X"})).unwrap();
    s.run("bookmark.remove", &json!({"index": 1})).unwrap();
    assert_eq!(s.run("bookmark.toggleFile", &json!({"path": "B.md"})).unwrap()["bookmarked"], json!(false));
    let l = s.run("bookmark.list", &json!({})).unwrap();
    let labels: Vec<&str> = l["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap()).collect();
    assert_eq!(labels, vec!["X", "A#Part", "notes"]);

    let r = s.run("bookmark.open", &json!({"index": 1})).unwrap();
    assert_eq!(r["opened"], json!("A.md"));
    assert_eq!(s.tab.sel.focus.block, 1, "at the heading");
    s.run("bookmark.open", &json!({"index": 0})).unwrap();
    assert_eq!((s.workspace.left_view, s.search_query.as_str()), (crate::LeftView::Search, "tag:#x"));
    assert!(s.run("bookmark.open", &json!({"index": 9})).is_err());

    s.run("file.rename", &json!({"from": "A.md", "to": "notes/A2.md"})).unwrap();
    let l = s.run("bookmark.list", &json!({})).unwrap();
    assert_eq!(l["items"][1]["path"], json!("notes/A2.md"), "{l}");
    // A new session reads the saved list.
    let mut again = Session::new(Document::new());
    again.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(again.run("bookmark.list", &json!({})).unwrap()["items"].as_array().map(Vec::len), Some(3));

    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    let a = s.run("nav.openRandomNote", &json!({"seed": 7})).unwrap();
    assert_ne!(a["opened"], json!("B.md"));
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    assert_eq!(s.run("nav.openRandomNote", &json!({"seed": 7})).unwrap()["opened"], a["opened"]);
    s.run("workspace.showBookmarks", &json!({})).unwrap();
    assert_eq!(s.workspace.left_view, crate::LeftView::Bookmarks);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Insert Template: the template folder's notes are listed; one is inserted at the caret with
/// its placeholders filled, and its properties join the note's (the note's own win).
#[test]
fn a_template_is_inserted_with_its_placeholders_filled() {
    let (dir, mut s) = temp_vault("template");
    std::fs::create_dir_all(dir.join("Templates/work")).unwrap();
    std::fs::write(
        dir.join("Templates/Meeting.md"),
        "---\ntags: meeting\nstatus: draft\n---\n# {{title}} — {{date:dddd D MMMM}}\nAt {{time}}, {{date}}. {{unknown}} {{\n",
    )
    .unwrap();
    std::fs::write(dir.join("Templates/work/Weekly.md"), "week {{date:YYYY-[W]MM}}\n").unwrap();
    std::fs::write(dir.join("Plan.md"), "---\nstatus: done\n---\nintro\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(matches!(s.run("tools.insertTemplate", &json!({})), Err(crate::CmdError::Disabled(_))));
    s.run("templates.setFolder", &json!({"folder": "Templates"})).unwrap();
    assert_eq!(s.run("tools.insertTemplate", &json!({})).unwrap()["templates"], json!(["Meeting", "work/Weekly"]));

    s.run("file.open", &json!({"path": "Plan.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.enter", &json!({})).unwrap();
    let r = s.run("tools.insertTemplate", &json!({"name": "Meeting", "now": "2026-10-21T09:05"})).unwrap();
    assert_eq!(r["properties"], json!(["tags"]));
    assert_eq!(s.tab.doc.plain_text(), "intro\n# Plan — Wednesday 21 October\nAt 09:05, 2026-10-21. {{unknown}} {{");
    s.run("file.save", &json!({})).unwrap();
    let saved = std::fs::read_to_string(dir.join("Plan.md")).unwrap();
    assert!(saved.starts_with("---\nstatus: done\ntags: meeting\n---\n"), "{saved}");
    // One undo step takes it all back.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "intro\n");
    assert!(s.run("tools.insertTemplate", &json!({"name": "../Plan"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Typing `[[`: the notes are suggested for what follows it, best match first; accepting one
/// writes its shortest link and closes it, reusing a `]]` already there.
#[test]
fn typing_a_link_suggests_notes_and_completes_it() {
    let (dir, mut s) = temp_vault("suggest");
    std::fs::create_dir_all(dir.join("work")).unwrap();
    for (f, t) in
        [("Project plan.md", ""), ("work/Plan.md", ""), ("Old plans.md", ""), ("work/Notes.md", ""), ("Plan.md", "")]
    {
        std::fs::write(dir.join(f), t).unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.new", &json!({"name": "Draft"})).unwrap();
    s.run("text.insert", &json!({"text": "see [[pla"})).unwrap();
    let r = s.run("link.suggest", &json!({})).unwrap();
    assert_eq!(r["typing"], json!(true));
    assert_eq!(r["query"], json!("pla"));
    let paths: Vec<&str> = r["notes"].as_array().unwrap().iter().map(|n| n["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["Plan.md", "work/Plan.md", "Old plans.md", "Project plan.md"]);
    assert_eq!(r["notes"][1]["link"], json!("work/Plan"), "a name shared by two notes: the path");

    s.run("link.completeWikilink", &json!({"target": "work/Plan"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "see [[work/Plan]]");
    assert_eq!(s.tab.sel.focus.off, "see [[work/Plan]]".len());
    assert_eq!(s.run("link.suggest", &json!({})).unwrap()["typing"], json!(false));

    // Inside brackets typed in pairs: the `]]` after the caret is reused.
    s.run("text.insert", &json!({"text": " [[No]]"})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    s.run("link.completeWikilink", &json!({"target": "Notes"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "see [[work/Plan]] [[Notes]]");
    // After `#`: the note's headings; after `|`: its aliases.
    std::fs::write(dir.join("Plan.md"), "---\naliases: [The plan, Roadmap]\n---\n# Goals\ntext\n## Next steps ##\n")
        .unwrap();
    s.run("text.insert", &json!({"text": " [[Plan#next"})).unwrap();
    let r = s.run("link.suggest", &json!({})).unwrap();
    assert_eq!((r["mode"].clone(), r["notes"][0]["link"].clone()), (json!("heading"), json!("Plan#Next steps")));
    assert_eq!(r["notes"].as_array().unwrap().len(), 1);
    s.run("link.completeWikilink", &json!({"target": "Plan#Next steps"})).unwrap();
    assert!(s.tab.doc.plain_text().ends_with("[[Plan#Next steps]]"));
    s.run("text.insert", &json!({"text": " [[Plan|road"})).unwrap();
    let r = s.run("link.suggest", &json!({})).unwrap();
    assert_eq!(r["notes"], json!([{"name": "Roadmap", "folder": "alias", "link": "Plan|Roadmap"}]));
    // `[[#`: the open note's own headings.
    s.run("text.insert", &json!({"text": "]] [[#"})).unwrap();
    assert_eq!(s.run("link.suggest", &json!({})).unwrap()["notes"], json!([]));
    s.run("text.insert", &json!({"text": "]]"})).unwrap();
    assert!(matches!(s.run("link.completeWikilink", &json!({"target": "x"})), Err(crate::CmdError::Disabled(_))));
    let _ = std::fs::remove_dir_all(&dir);
}

/// BUGS.md « Vue Graphe : this note / everything »: the graph button opens the open note's
/// local graph (depth: the setting, 2 by default), else the whole vault's; Mod+click opens
/// the whole vault's in a new tab. Each tab keeps its own graph.
#[test]
fn the_graph_button_opens_the_local_graph_of_the_open_note() {
    let (dir, mut s) = temp_vault("graphbutton");
    std::fs::write(dir.join("A.md"), "[[B]]").unwrap();
    std::fs::write(dir.join("B.md"), "[[C]]").unwrap();
    std::fs::write(dir.join("C.md"), "[[D]]").unwrap();
    std::fs::write(dir.join("D.md"), "end").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    // No note: the whole vault.
    let r = s.run("graph.open", &json!({})).unwrap();
    assert_eq!(r["view"]["local"], json!(false));
    assert_eq!(tab_titles(&s), ["Graph view"]);
    s.run("graph.close", &json!({})).unwrap();
    // A note: its neighbourhood, two links deep (A, B, C; not D).
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let r = s.run("graph.open", &json!({})).unwrap();
    assert_eq!(r["view"]["local"], json!(true));
    assert_eq!(r["view"]["query"]["depth"], json!(2));
    assert_eq!(r["nodes"], json!(3));
    assert_eq!(tab_titles(&s), ["Local graph · A"]);
    // The setting changes the depth, and is saved with the vault.
    s.run("graph.close", &json!({})).unwrap();
    s.run("graph.setLocalDepth", &json!({"depth": 3})).unwrap();
    assert_eq!(s.run("graph.open", &json!({})).unwrap()["nodes"], json!(4));
    assert!(s.run("graph.setLocalDepth", &json!({"depth": 9})).is_err());
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.options.local_graph_depth, 3);
    // Mod+click: the whole vault in a new tab; the local graph stays in its tab.
    s.run("graph.open", &json!({"global": true, "newTab": true})).unwrap();
    assert_eq!(tab_titles(&s), ["Local graph · A", "Graph view"]);
    assert_eq!(s.tabs()[1].graph, Some("global"));
    assert!(s.tab.graph_view.as_ref().is_some_and(|g| !g.local) && s.tab.path.is_none());
    s.run("workspace.prevTab", &json!({})).unwrap();
    assert!(s.tab.graph_view.as_ref().is_some_and(|g| g.local));
    assert!(s.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")));
    // Closing a graph tab with no note leaves its note tab.
    s.run("workspace.closeTab", &json!({"index": 1})).unwrap();
    assert_eq!(s.tab_count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// BUGS.md « Vue Graphe : zoom »: commands zoom the graph (the window applies each once).
#[test]
fn zoom_commands_ask_the_graph_view_to_zoom() {
    let (dir, mut s) = temp_vault("graphzoom");
    assert!(s.run("graph.zoomIn", &json!({})).is_err(), "no graph view open");
    s.run("graph.openGlobal", &json!({})).unwrap();
    let a = s.run("graph.zoomIn", &json!({})).unwrap();
    let b = s.run("graph.zoomOut", &json!({})).unwrap();
    let c = s.run("graph.zoomToFit", &json!({})).unwrap();
    assert_eq!(
        (a["zoom"]["step"].clone(), b["zoom"]["step"].clone(), c["zoom"]["step"].clone()),
        (json!(1), json!(-1), json!(0))
    );
    assert_eq!(c["zoom"]["serial"], json!(3));
    assert_eq!(s.registry().get("graph.zoomIn").map(|c| c.shortcut), Some("Mod+="));
    let _ = std::fs::remove_dir_all(&dir);
}

/// BUGS.md « Ouverture : onglets par défaut »: a session that keeps its tabs (the desktop
/// app) saves them in `.pyrite/workspace.json` and reopens them with the vault, the active
/// one active; the "Reopen tabs at startup" setting turns it off.
#[test]
fn the_tabs_come_back_when_the_vault_opens_again() {
    let (dir, mut s) = temp_vault("restoretabs");
    std::fs::write(dir.join("A.md"), "alpha").unwrap();
    std::fs::write(dir.join("notes/B.md"), "beta").unwrap();
    s.remember_workspace();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "notes/B.md", "newTab": true})).unwrap();
    s.run("graph.openGlobal", &json!({"newTab": true})).unwrap();
    s.run("workspace.goToTab", &json!({"index": 1})).unwrap();
    assert!(dir.join(".pyrite/workspace.json").exists());
    let reopen = || {
        let mut t = Session::new(Document::new());
        t.remember_workspace();
        t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        t
    };
    let t = reopen();
    assert_eq!(tab_titles(&t), ["A", "B", "Graph view"]);
    assert_eq!(t.active_tab(), 1);
    assert!(!t.tab.dirty && !t.can_undo(), "reopened notes are not edits");
    assert_eq!(t.tab.doc.plain_text(), "beta");
    // Each note's caret comes back when the window saved them on closing.
    s.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("workspace.goToTab", &json!({"index": 1})).unwrap();
    s.run("select.text", &json!({"text": "et"})).unwrap();
    s.save_workspace();
    let mut t = reopen();
    assert_eq!(t.active_tab(), 1);
    assert_eq!(t.selected_text(), "et");
    t.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    assert_eq!(t.tab.sel, crate::Selection::caret(t.tab.doc.end()));
    // A note that is gone is skipped.
    std::fs::remove_file(dir.join("A.md")).unwrap();
    assert_eq!(tab_titles(&reopen()), ["B", "Graph view"]);
    // An agent's session never reopens them by itself; asked for, they come back.
    let mut agent = Session::new(Document::new());
    agent.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(agent.tab_is_empty());
    agent.run("workspace.restoreTabs", &json!({})).unwrap();
    assert_eq!(tab_titles(&agent), ["B", "Graph view"]);
    // Off: the vault opens on an empty tab.
    s.run("workspace.setRestoreTabs", &json!({"value": false})).unwrap();
    assert!(reopen().tab_is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// BUGS.md « options sur les nœuds »: Copy path (three ways) and Move file to a folder.
#[test]
fn notes_paths_are_copied_and_notes_moved_into_folders() {
    let (dir, mut s) = temp_vault("copypath");
    std::fs::write(dir.join("notes/Été 2.md"), "x").unwrap();
    std::fs::write(dir.join("A.md"), "[[Été 2]]").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let vault = dir.file_name().unwrap().to_str().unwrap().to_string();
    let url = s.run("file.copyUrl", &json!({"path": "notes/Été 2.md"})).unwrap();
    assert_eq!(url["text"], json!(format!("pyrite://open?vault={vault}&file=notes%2F%C3%89t%C3%A9%202")));
    assert_eq!(s.clipboard, url["text"].as_str().unwrap());
    assert_eq!(s.run("file.copyPath", &json!({"path": "notes/Été 2.md"})).unwrap()["text"], json!("notes/Été 2.md"));
    let sys = s.run("file.copySystemPath", &json!({"path": "notes/Été 2.md"})).unwrap();
    assert!(std::path::Path::new(sys["text"].as_str().unwrap()).is_absolute());
    assert!(s.run("file.copyPath", &json!({})).is_err(), "no note open, no path");
    assert_eq!(s.run("vault.folders", &json!({})).unwrap()["folders"], json!(["", "notes"]));
    s.run("vault.moveFile", &json!({"from": "notes/Été 2.md", "folder": ""})).unwrap();
    assert!(dir.join("Été 2.md").exists());
    assert!(s.run("vault.moveFile", &json!({"from": "Été 2.md", "folder": ""})).is_err());
    s.run("vault.moveFile", &json!({"from": "A.md", "folder": "notes"})).unwrap();
    assert!(dir.join("notes/A.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// BUGS.md « Mode Plein Écran »: F11 toggles full screen; Settings › Full screen chooses the
/// whole window or Focus Mode (dim the other paragraphs, deleting allowed or not, the line
/// kept centred). Defaults: normal paragraphs, deleting allowed, not centred.
#[test]
fn full_screen_and_focus_mode_without_deleting() {
    let (dir, mut s) = temp_vault("focus");
    std::fs::write(dir.join("A.md"), "one two").unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    assert_eq!(s.registry().get("workspace.toggleFullscreen").map(|c| c.shortcut), Some("F11"));
    let o = &s.options;
    assert!(!o.focus_dim && o.focus_allow_delete && !o.focus_typewriter);
    s.run("workspace.toggleFullscreen", &json!({})).unwrap();
    assert!(s.workspace.fullscreen && !s.focus_mode(), "normal full screen by default");
    s.run("workspace.setFullscreenMode", &json!({"mode": "focus"})).unwrap();
    assert!(s.focus_mode());
    // Deleting allowed: Backspace deletes.
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one tw");
    // Off: what is written stays.
    s.run("focus.setAllowDelete", &json!({"value": false})).unwrap();
    for id in ["text.backspace", "text.delete", "text.deleteWordBackward", "edit.undo"] {
        assert!(matches!(s.run(id, &json!({})), Err(crate::CmdError::Disabled(_))), "{id}");
    }
    s.run("select.text", &json!({"text": "one"})).unwrap();
    assert!(s.run("edit.cut", &json!({})).is_err());
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one! tw", "typing over a selection adds after it");
    s.run("select.text", &json!({"text": "tw"})).unwrap();
    s.run("edit.paste", &json!({"text": "o"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one! two");
    // Leaving full screen gives deleting back; the settings are the vault's.
    s.run("workspace.toggleFullscreen", &json!({"value": false})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one! tw");
    s.run("focus.setDimParagraphs", &json!({"value": true})).unwrap();
    s.run("focus.setTypewriter", &json!({"value": true})).unwrap();
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let o = &t.options;
    assert!(o.focus_dim && !o.focus_allow_delete && o.focus_typewriter);
    assert_eq!(o.fullscreen_mode, crate::options::FullscreenMode::Focus);
    assert!(!t.workspace.fullscreen, "full screen itself is not saved");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The time-lapse: notes appear in the order they were made (their `created` or `date`
/// property, else their file's date), each growing out of a linked note born before it; tags
/// appear with their first note; the SVG export can play it.
#[test]
fn the_time_lapse_replays_the_vault_growing() {
    let (dir, mut s) = temp_vault("timelapse");
    std::fs::write(dir.join("Seed.md"), "---\ncreated: 2024-01-05\n---\nthe first #idea").unwrap();
    std::fs::write(dir.join("Branch.md"), "---\ndate: 2024-03-01 10:30\n---\n[[Seed]]").unwrap();
    std::fs::write(dir.join("Leaf.md"), "---\ncreated: \"2025-02-01\"\ndate: 2020-01-01\n---\n[[Branch]] #idea")
        .unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let r = s.run("graph.timelapse", &json!({"tags": true})).unwrap();
    let ids: Vec<&str> = r["steps"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["Seed.md", "#idea", "Branch.md", "Leaf.md"]);
    assert_eq!(r["from"], json!("2024-01-05"));
    assert_eq!(r["to"], json!("2025-02-01"), "`created` wins over `date`");
    let leaf = &r["steps"][3];
    assert_eq!(
        (leaf["born"].clone(), leaf["from"].clone(), leaf["at"].clone()),
        (json!("2025-02-01"), json!("Branch.md"), json!(1.0))
    );
    assert_eq!(r["steps"][0]["at"], json!(0.0));
    assert_eq!(r["playing"], json!(false));
    // The graph view plays it (once per command).
    s.run("graph.openGlobal", &json!({})).unwrap();
    s.run("graph.timelapse", &json!({})).unwrap();
    assert_eq!(s.tab.graph_view.as_ref().map(|g| g.timelapse), Some(1));
    // An animated SVG: everything hidden first, then fading in.
    let svg = s.run("graph.exportSvg", &json!({"animate": true, "seconds": 10})).unwrap()["svg"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(svg.contains(r#"attributeName="opacity""#) && svg.contains(r#"begin="10.00s""#), "{svg}");
    assert!(!s.run("graph.exportSvg", &json!({})).unwrap()["svg"].as_str().unwrap().contains("<animate"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Dates come from the frontmatter only; anything else is no date.
#[test]
fn dates_are_read_from_the_frontmatter() {
    use crate::graph_view::date_from_frontmatter as d;
    assert_eq!(d("---\ncreated: 1970-01-02\n---\n"), Some(86_400));
    assert_eq!(d("---\ndate: '1970-01-01T01:00'\n---"), Some(3600));
    assert_eq!(d("---\ncreated: 1970-01-01 00:00:05+02:00\n---"), Some(5));
    for none in [
        "",
        "created: 2024-01-01",
        "---\ntitle: x\n---\ncreated: 2024-01-01",
        "---\ncreated: soon\n---",
        "---\ncreated: 2024-02-30\n---",
    ] {
        assert_eq!(d(none), None, "{none}");
    }
}

/// Copied vaults (every note with the same date) still unfold: out from the most linked note.
#[test]
fn a_vault_without_dates_grows_from_its_hub() {
    use crate::graph_view::{GraphQuery, build, timeline};
    let mut g = crate::graph::LinkGraph::new();
    for (p, t) in [("A.md", "[[Hub]]"), ("B.md", "[[Hub]]"), ("Hub.md", "[[C]]"), ("C.md", ""), ("Lone.md", "")] {
        g.index_note(&pyrite_model::VaultPath::new(p).unwrap(), t);
    }
    let d = build(&g, &GraphQuery::default());
    let t = timeline(&d, &vec![Some(1_000); d.nodes.len()]);
    let first = t.order.first().map(|&i| d.nodes[i as usize].id.as_str());
    assert_eq!(first, Some("Hub.md"));
    let lone = d.index_of("Lone.md").unwrap();
    assert_eq!(t.order.last().copied(), Some(lone as u32), "an island comes last");
    assert!(t.parent[lone].is_none());
    let a = d.index_of("A.md").unwrap();
    assert_eq!(t.parent[a], Some(d.index_of("Hub.md").unwrap() as u32));
    // Hostile input: no dates, empty graph, a short `born` list.
    let _ = timeline(&d, &[]);
    let _ = timeline(&crate::graph_view::GraphData::default(), &[]);
}

/// Attachments: a file added goes to the attachments folder (Settings › Files and links) under
/// a free name and is embedded at the caret; embeds resolve by path, from the note's folder, or
/// by name anywhere in the vault.
#[test]
fn attachments_are_added_and_embeds_resolve() {
    let (dir, mut s) = temp_vault("attach");
    let outside = std::env::temp_dir().join(format!("pyrite-attach-src-{}", std::process::id()));
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("Photo one.png"), b"\x89PNG fake").unwrap();
    std::fs::write(dir.join("notes/A.md"), "x").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "notes/A.md"})).unwrap();
    s.run("files.setAttachmentFolder", &json!({"folder": "assets"})).unwrap();
    let src = outside.join("Photo one.png");
    let r = s.run("file.addAttachment", &json!({"source": src})).unwrap();
    assert_eq!(r["embed"], json!("![[Photo one.png]]"));
    assert!(dir.join("assets/Photo one.png").exists());
    assert_eq!(s.tab.doc.plain_text(), "![[Photo one.png]]x");
    // Again: a free name.
    let r = s.run("file.addAttachment", &json!({"source": src, "insert": false})).unwrap();
    assert_eq!(r["path"], json!("assets/Photo one 1.png"));
    // Under the note's folder.
    s.run("files.setAttachmentFolder", &json!({"folder": "./img"})).unwrap();
    s.run("file.addAttachment", &json!({"source": src, "insert": false})).unwrap();
    assert!(dir.join("notes/img/Photo one.png").exists());
    let r = s.run("link.resolveEmbed", &json!({"target": "Photo one.png|300"})).unwrap();
    assert_eq!(r, json!({"kind": "image", "path": "assets/Photo one.png", "width": 300.0}));
    let r = s.run("link.resolveEmbed", &json!({"target": "img/Photo%20one.png"})).unwrap();
    assert_eq!(r["path"], json!("notes/img/Photo one.png"), "from the note's folder");
    assert_eq!(
        s.run("link.resolveEmbed", &json!({"target": "A#Intro"})).unwrap(),
        json!({"kind": "note", "path": "notes/A.md", "heading": "Intro"})
    );
    assert_eq!(
        s.run("link.resolveEmbed", &json!({"target": "../../etc/passwd.png"})).unwrap()["kind"],
        json!("missing")
    );
    assert!(s.run("files.setAttachmentFolder", &json!({"folder": "../out"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside);
}

/// The outline lists the headings; search finds notes by words, phrases, exclusions, path and
/// tags, with highlighted lines; the switcher ranks fuzzy matches; the tags pane counts nested tags.
#[test]
fn outline_search_switcher_and_tags() {
    let (dir, mut s) = temp_vault("searchpane");
    std::fs::write(
        dir.join("notes/Weekly plan.md"),
        "# Plan\nShip the search pane #work/pyrite\n## Later ##\nfix the draft",
    )
    .unwrap();
    std::fs::write(dir.join("Groceries.md"), "plan: buy bread #home").unwrap();
    std::fs::write(dir.join("Draft.md"), "a plan with a draft #work").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "notes/Weekly plan.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let o = s.run("document.outline", &json!({})).unwrap();
    assert_eq!(
        o["headings"],
        json!([{"level": 1, "text": "Plan", "block": 0}, {"level": 2, "text": "Later", "block": 2}])
    );
    assert_eq!(o["current"], json!(1));
    let r = s.run("search.global", &json!({"query": "plan -draft"})).unwrap();
    assert_eq!(r["count"], json!(1));
    assert_eq!(r["results"][0]["path"], json!("Groceries.md"));
    assert_eq!(r["results"][0]["matches"][0]["ranges"], json!([[0, 4]]));
    let r = s.run("search.global", &json!({"query": "tag:work"})).unwrap();
    assert_eq!(r["count"], json!(2), "nested tags count");
    let r = s.run("search.global", &json!({"query": "\"search pane\" path:notes"})).unwrap();
    assert_eq!((r["count"].clone(), r["results"][0]["active"].clone()), (json!(1), json!(true)));
    // Unsaved text of the open note is searched.
    s.run("text.insert", &json!({"text": " zebra"})).unwrap();
    assert_eq!(s.run("search.global", &json!({"query": "zebra"})).unwrap()["count"], json!(1));
    assert!(s.run("search.global", &json!({"query": "-only"})).is_err());
    // OR, groups, regular expressions, line scopes, properties.
    let r = s.run("search.global", &json!({"query": "bread OR zebra"})).unwrap();
    assert_eq!(r["count"], json!(2));
    let r = s.run("search.global", &json!({"query": r"/dr\w+t/ -(tag:home)"})).unwrap();
    assert_eq!(r["count"], json!(2), "Draft.md and the weekly plan");
    let r = s.run("search.global", &json!({"query": "line:(ship draft)"})).unwrap();
    assert_eq!(r["count"], json!(0), "never on one line");
    assert!(s.run("search.global", &json!({"query": "/(/"})).is_err(), "an invalid regex says why");
    std::fs::write(dir.join("Status.md"), "---\nstatus: done\n---\nbody").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    let r = s.run("search.global", &json!({"query": "[status:done]"})).unwrap();
    assert_eq!(r["results"][0]["path"], json!("Status.md"));
    let q = s.run("nav.quickSwitcher", &json!({"query": "wp"})).unwrap();
    assert_eq!(q["notes"][0], json!("notes/Weekly plan.md"));
    let t = s.run("search.tags", &json!({})).unwrap();
    assert!(t["counts"].as_array().unwrap().contains(&json!({"tag": "work", "count": 2, "nested": false})));
    // Panels: the views and the search query.
    s.run("select.text", &json!({"text": "zebra"})).unwrap();
    let r = s.run("workspace.showSearch", &json!({})).unwrap();
    assert_eq!(r["query"], json!("zebra"));
    assert_eq!(s.workspace.left_view, crate::LeftView::Search);
    s.run("workspace.showOutline", &json!({})).unwrap();
    assert_eq!(s.workspace.right_view, crate::RightView::Outline);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Export to PDF: next to the note by default, or where asked; the note is unchanged.
#[test]
fn notes_are_exported_to_pdf() {
    let (dir, mut s) = temp_vault("pdf");
    std::fs::write(dir.join("notes/Trip.md"), "# Trip\nSome **text**.").unwrap();
    s.run("file.open", &json!({"path": "notes/Trip.md"})).unwrap();
    let r = s.run("file.exportPdf", &json!({})).unwrap();
    assert_eq!(r["pages"], json!(1));
    let pdf = std::fs::read(dir.join("notes/Trip.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7") && pdf.ends_with(b"%%EOF\n"));
    s.run("file.exportPdf", &json!({"path": "out/letter.pdf", "pageSize": "letter"})).unwrap();
    assert!(
        String::from_utf8_lossy(&std::fs::read(dir.join("out/letter.pdf")).unwrap())
            .contains("/MediaBox [0 0 612.00 792.00]")
    );
    assert!(s.run("file.exportPdf", &json!({"pageSize": "a0"})).is_err());
    assert!(!s.tab.dirty);

    // #13: a picture embedded alone on its line is drawn (with its transparency); page numbers.
    let mut png = Vec::new();
    image::RgbaImage::from_fn(40, 20, |x, _| image::Rgba([200, 30, 30, if x < 20 { 255 } else { 0 }]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    std::fs::write(dir.join("notes/red.png"), &png).unwrap();
    std::fs::write(
        dir.join("notes/Pics.md"),
        "# Pics\n![[red.png|100]]\ntext ![[red.png]] inline\n![missing](nope.png)",
    )
    .unwrap();
    s.run("file.open", &json!({"path": "notes/Pics.md"})).unwrap();
    s.run("file.exportPdf", &json!({"pageNumbers": true})).unwrap();
    let pdf = String::from_utf8_lossy(&std::fs::read(dir.join("notes/Pics.pdf")).unwrap()).into_owned();
    assert_eq!(pdf.matches("/Subtype /Image").count(), 2, "the picture and its alpha");
    assert!(pdf.contains("/Width 40 /Height 20 /ColorSpace /DeviceRGB") && pdf.contains("/SMask"));
    assert!(pdf.contains("/XObject << /Im0"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Panes (R1b): each pane has its own tabs; splitting adds a pane with a new tab beside (or
/// under) the focused one, as many as wanted (16 at most); the active tab is the focused
/// pane's; a new tab opens in the focused pane; Next Tab cycles in the pane; a pane whose last
/// tab closes goes; Close Split puts every tab in one pane.
#[test]
fn panes_split_and_follow_the_active_tab() {
    use crate::panes::PaneNode;
    let (dir, mut s) = temp_vault("split");
    for n in ["A", "B", "C", "D"] {
        std::fs::write(dir.join(format!("{n}.md")), n).unwrap();
    }
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let a = s.tab_id();
    assert!(s.run("workspace.focusOtherPane", &json!({})).is_err(), "one pane");
    s.run("workspace.splitVertical", &json!({})).unwrap();
    assert!(matches!(&s.panes().root, PaneNode::Split { vertical: true, children, .. } if children.len() == 2));
    assert!(s.tab_is_empty() && s.tab_id() != a);
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    let b = s.tab_id();
    // The other pane shows A, parked.
    assert_eq!(s.parked_view(a).map(|v| (v.0.plain_text(), v.2)), Some(("A".into(), None)));
    s.run("workspace.focusOtherPane", &json!({})).unwrap();
    assert_eq!(s.tab_id(), a);
    // A new tab opens in the focused pane, after its tab.
    s.run("file.open", &json!({"path": "C.md", "newTab": true})).unwrap();
    let c = s.tab_id();
    let panes = s.panes().panes();
    assert_eq!(panes.iter().map(|p| p.tabs.clone()).collect::<Vec<_>>(), vec![vec![a, c], vec![b]]);
    let titles: Vec<String> = s.tabs().into_iter().map(|t| t.title).collect();
    assert_eq!(titles, ["A", "C", "B"], "pane after pane");
    // Next Tab stays in the pane.
    s.run("workspace.nextTab", &json!({})).unwrap();
    assert_eq!(s.tab_id(), a);
    s.run("workspace.nextTab", &json!({})).unwrap();
    assert_eq!(s.tab_id(), c);
    // A third pane, under the first: a tree.
    s.run("workspace.splitHorizontal", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "D.md"})).unwrap();
    let d = s.tab_id();
    assert_eq!(s.panes().pane_count(), 3);
    let r = s.run("workspace.tabs", &json!({})).unwrap();
    assert_eq!(r["panes"]["root"]["kind"], json!("split"));
    assert_eq!(r["panes"]["root"]["children"][0]["kind"], json!("split"), "{r}");
    // Going to a tab of another pane focuses that pane.
    let at_b = s.tab_index(b).unwrap();
    s.run("workspace.goToTab", &json!({"index": at_b})).unwrap();
    assert_eq!(s.panes().focused().map(|p| p.shown), Some(b));
    // Closing a pane's last tab closes the pane; the pane before it gets the focus.
    s.run("workspace.closeTab", &json!({})).unwrap();
    assert_eq!(s.panes().pane_count(), 2);
    assert_eq!(s.tab_id(), d);
    s.run("workspace.unsplit", &json!({})).unwrap();
    assert_eq!(s.panes().pane_count(), 1);
    assert_eq!(s.panes().order(), vec![a, c, d]);
    assert_eq!(s.tab_id(), d, "the active tab stays");
    // Close other tabs: one tab, one pane.
    s.run("workspace.splitVertical", &json!({})).unwrap();
    s.run("workspace.closeOtherTabs", &json!({})).unwrap();
    assert_eq!((s.panes().pane_count(), s.tab_count()), (1, 1));
    for _ in 0..20 {
        let _ = s.run("workspace.splitVertical", &json!({}));
    }
    assert_eq!(s.panes().pane_count(), crate::panes::MAX_PANES);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Canvas: a new board opens in its tab; cards, notes, links, groups and arrows are added,
/// moved (a group takes its cards), resized, edited, removed; every change is saved as JSON
/// Canvas and can be undone; the tab, file.open and the saved tabs know canvases.
#[test]
fn canvases_hold_cards_and_arrows() {
    let (dir, mut s) = temp_vault("canvas");
    std::fs::write(dir.join("notes/Idea.md"), "# Idea").unwrap();
    let r = s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    assert_eq!(r["created"], json!("Board.canvas"));
    assert_eq!(s.tabs()[0].title, "Board");
    assert!(s.tabs()[0].canvas && !s.tab_is_empty());
    let a =
        s.run("canvas.addCard", &json!({"text": "First", "x": 0, "y": 0})).unwrap()["id"].as_str().unwrap().to_string();
    let b = s.run("canvas.addNote", &json!({"file": "notes/Idea.md"})).unwrap()["id"].as_str().unwrap().to_string();
    assert!(s.run("canvas.addNote", &json!({"file": "nope.md"})).is_err());
    s.run("canvas.addLink", &json!({"url": "https://example.org", "x": 0, "y": 500})).unwrap();
    let e = s.run("canvas.connect", &json!({"from": a, "to": b, "fromSide": "right", "toSide": "left"})).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(s.run("canvas.connect", &json!({"from": a, "to": "zz"})).is_err());
    let g = s.run("canvas.addGroup", &json!({"label": "Start", "around": [a]})).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    // Saved as JSON Canvas: the note card is to the right of the first card.
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("Board.canvas")).unwrap()).unwrap();
    assert_eq!(saved["nodes"].as_array().unwrap().len(), 4);
    assert_eq!(saved["nodes"][0]["type"], json!("group"), "groups first");
    assert_eq!(saved["edges"][0]["fromNode"], json!(a));
    assert!(saved["nodes"][2]["x"].as_i64().unwrap() >= 250);
    // Moving the group takes its card along.
    let gx = s.tab.canvas.as_ref().unwrap().canvas.card(&g).unwrap().x;
    s.run("canvas.moveCard", &json!({"id": g, "x": gx + 100, "y": 0})).unwrap();
    assert_eq!(s.tab.canvas.as_ref().unwrap().canvas.card(&a).unwrap().x, 100);
    s.run("canvas.resizeCard", &json!({"id": a, "width": 300, "height": 5})).unwrap();
    assert_eq!(s.tab.canvas.as_ref().unwrap().canvas.card(&a).unwrap().height, 20);
    s.run("canvas.editCard", &json!({"id": a, "text": "Changed", "color": "4"})).unwrap();
    assert!(s.run("canvas.editCard", &json!({"id": a, "color": "red"})).is_err());
    // Removing a card takes its arrows; undo brings them back.
    let r = s.run("canvas.removeCard", &json!({"id": b})).unwrap();
    assert_eq!(r["arrows"], json!(1));
    s.run("canvas.undo", &json!({})).unwrap();
    assert!(s.tab.canvas.as_ref().unwrap().canvas.edges.iter().any(|x| x.id == e));
    s.run("canvas.redo", &json!({})).unwrap();
    assert!(s.tab.canvas.as_ref().unwrap().canvas.edges.is_empty());
    // Opening a note leaves the canvas; file.open brings it back.
    s.run("file.open", &json!({"path": "notes/Idea.md"})).unwrap();
    assert!(s.tab.canvas.is_none());
    s.run("file.open", &json!({"path": "Board.canvas", "newTab": true})).unwrap();
    assert_eq!(s.tab.canvas.as_ref().unwrap().canvas.card(&a).unwrap().text.as_deref(), Some("Changed"));
    assert_eq!(s.tabs()[1].title, "Board");
    // R3: a parameter of the wrong type is refused, naming it (it used to be ignored).
    let bad = s.run("canvas.addCard", &json!({"x": "far"})).unwrap_err().to_string();
    assert!(bad.contains("`x`"), "{bad}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A name can't hold `/ \ : * ? " < > |` (as in Obsidian): `file.rename` refuses it and leaves
/// the note where it was; folders in `to` still move it.
#[test]
fn renaming_refuses_characters_a_name_cant_hold() {
    let (dir, mut s) = temp_vault("bad-names");
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    for bad in ["Plan: B.md", "Why?.md", "a|b.md", "notes/x*y.md"] {
        let e = s.run("file.rename", &json!({"to": bad})).unwrap_err();
        assert!(matches!(e, crate::CmdError::Params(_)), "{bad}: {e}");
    }
    assert!(dir.join("A.md").exists());
    s.run("file.rename", &json!({"to": "notes/Plan B.md"})).unwrap();
    assert!(dir.join("notes/Plan B.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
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

/// Bug "Barre supérieure fusionnée": a canvas takes a medium of the vault (Add media from
/// vault): without a file, the vault's pictures, PDFs, sounds and videos to choose from; a
/// note or a missing file is refused.
#[test]
fn a_canvas_adds_a_medium_of_the_vault() {
    let (dir, mut s) = temp_vault("canvas-media");
    std::fs::create_dir_all(dir.join("pictures")).unwrap();
    std::fs::write(dir.join("pictures/photo.png"), b"png").unwrap();
    std::fs::write(dir.join("talk.mp3"), b"mp3").unwrap();
    std::fs::write(dir.join("notes/Idea.md"), "# Idea").unwrap();
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    let r = s.run("canvas.addMedia", &json!({})).unwrap();
    assert_eq!(r["media"], json!(["pictures/photo.png", "talk.mp3"]));
    let id =
        s.run("canvas.addMedia", &json!({"file": "pictures/photo.png"})).unwrap()["id"].as_str().unwrap().to_string();
    let card = s.tab.canvas.as_ref().unwrap().canvas.card(&id).unwrap().clone();
    assert_eq!((card.kind.as_str(), card.file.as_deref()), ("file", Some("pictures/photo.png")));
    assert!(s.run("canvas.addMedia", &json!({"file": "notes/Idea.md"})).is_err());
    assert!(s.run("canvas.addMedia", &json!({"file": "nope.png"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug "Barre supérieure fusionnée": the window's own buttons are commands; each leaves its
/// request for the window. Help lists the main commands with their shortcuts.
#[test]
fn window_buttons_and_help_are_commands() {
    let mut s = Session::new(Document::new());
    assert_eq!(s.window_request, None);
    for (id, r) in [
        ("window.minimize", crate::window::Request::Minimize),
        ("window.toggleMaximize", crate::window::Request::ToggleMaximize),
        ("window.close", crate::window::Request::Close),
    ] {
        s.run(id, &json!({})).unwrap();
        assert_eq!(s.window_request.take(), Some(r));
    }
    let help = s.run("workspace.openHelp", &json!({})).unwrap();
    let palette = help["commands"].as_array().unwrap().iter().find(|c| c["id"] == "workspace.commandPalette").unwrap();
    assert_eq!(palette["shortcut"], json!("Mod+Shift+P"));
    assert!(help["commands"].as_array().unwrap().iter().any(|c| c["id"] == "tools.openDailyNote"));
    let mut on = |id: &str| s.run(id, &json!({})).unwrap()["workspace"].clone();
    assert_eq!(on("workspace.toggleLeftSidebar")["leftSidebar"], json!(false));
    assert_eq!(on("workspace.toggleLeftSidebar")["leftSidebar"], json!(true));
    assert_eq!(on("workspace.toggleRightSidebar")["rightSidebar"], json!(false));
}

/// Bug "changer de coffre" (2026-10-23): switching vaults showed the old vault's note, as if it
/// belonged to the new one. Now the old vault's notes are saved and its tabs closed (kept in its
/// own `.pyrite/workspace.json`); the new vault's tabs come back, else an empty tab. Going back
/// brings the old tabs back.
#[test]
fn switching_vaults_closes_the_old_vaults_tabs() {
    let (one, mut s) = temp_vault("switch-one");
    let (two, _) = temp_vault("switch-two");
    std::fs::write(one.join("A.md"), "alpha").unwrap();
    std::fs::write(one.join("notes/B.md"), "beta").unwrap();
    std::fs::write(two.join("C.md"), "gamma").unwrap();
    s.remember_workspace();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "notes/B.md", "newTab": true})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    s.run("vault.open", &json!({"path": two.to_str().unwrap()})).unwrap();
    // The edit was saved; nothing of the old vault is shown.
    assert_eq!(std::fs::read_to_string(one.join("notes/B.md")).unwrap(), "beta!");
    assert_eq!(s.tab_count(), 1);
    assert!(s.tab_is_empty() && s.tab.path.is_none(), "{:?}", s.tab.path);
    assert!(!s.has_closed_tab(), "Reopen Closed Tab can't bring a note of the old vault");
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    // Back in the first vault: its tabs come back; and the second's when going there again.
    s.run("vault.open", &json!({"path": one.to_str().unwrap()})).unwrap();
    assert_eq!(tab_titles(&s), ["A", "B"]);
    assert_eq!(s.tab.doc.plain_text(), "beta!");
    s.run("vault.open", &json!({"path": two.to_str().unwrap()})).unwrap();
    assert_eq!(tab_titles(&s), ["C"]);
    // Opening the open vault again changes nothing.
    s.run("vault.open", &json!({"path": two.to_str().unwrap()})).unwrap();
    assert_eq!(tab_titles(&s), ["C"]);
    let _ = std::fs::remove_dir_all(&one);
    let _ = std::fs::remove_dir_all(&two);
}

/// A new note with no file is never lost by a vault switch: the switch is refused, unless
/// `discard` gives it up.
#[test]
fn switching_vaults_keeps_an_unsaved_note_without_a_file() {
    let (one, mut s) = temp_vault("switch-unsaved-one");
    let (two, _) = temp_vault("switch-unsaved-two");
    s.tab.path = None;
    s.run("text.insert", &json!({"text": "draft"})).unwrap();
    assert!(s.tab.dirty && s.tab.path.is_none());
    let err = s.run("vault.open", &json!({"path": two.to_str().unwrap()})).unwrap_err().to_string();
    assert!(err.contains("discard"), "{err}");
    assert_eq!(s.vault_root.as_deref(), Some(one.canonicalize().unwrap().as_path()));
    assert_eq!(s.tab.doc.plain_text(), "draft");
    s.run("vault.open", &json!({"path": two.to_str().unwrap(), "discard": true})).unwrap();
    assert!(s.tab_is_empty());
    let _ = std::fs::remove_dir_all(&one);
    let _ = std::fs::remove_dir_all(&two);
}
