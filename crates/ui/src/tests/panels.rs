//! The side panels that find notes: search, tags, outline, backlinks, bookmarks, and find in
//! file.

use super::*;

/// The side panels' views: search (a click on a line opens the note on the hit), tags (a
/// click searches for the tag), outline (a click goes to the heading), properties (edit,
/// add).
#[test]
fn search_tags_outline_and_properties_panels() {
    let (dir, mut s) = vault("panels");
    std::fs::write(dir.join("Plan.md"), "---\nstatus: draft\n---\n# Goals\nship the #release soon\n## Risks\nnone")
        .unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    h.run();
    assert_eq!(h.state().session.workspace.left_view, pyrite_engine::LeftView::Search);
    h.get_by_role(egui::accesskit::Role::TextInput).click();
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("ship");
    h.run();
    assert_eq!(h.state().search.results().len(), 1);
    h.get_by_label("ship the #release soon").click();
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Plan.md")));
    assert_eq!(h.state().session.selected_text(), "ship");
    // Tags: a click searches for the tag.
    h.get_by_label("Show Tags").click();
    h.run();
    h.get_by_label("#release").click();
    h.run();
    assert_eq!(h.state().session.search_query, "tag:#release");
    assert_eq!(h.state().session.workspace.left_view, pyrite_engine::LeftView::Search);
    // Outline: a click goes to the heading.
    h.get_by_label("Show Outline").click();
    h.run();
    h.get_by_label("Risks").click();
    h.run();
    assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(2, 0));
    // Properties: edit a value.
    h.get_by_label("Show File Properties").click();
    h.run();
    let field =
        h.get_all_by_role(egui::accesskit::Role::TextInput).find(|n| n.value().as_deref() == Some("draft")).unwrap();
    field.click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_all_by_role(egui::accesskit::Role::TextInput)
        .find(|n| n.value().as_deref() == Some("draft"))
        .unwrap()
        .type_text("done");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.tab.doc.property("status").as_deref(), Some("done"));
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Embedded searches (#6): a `query` fence lists the notes it finds in place of its text,
/// leaves out its own note, shows why a query can't run, follows the vault, and opens a note.
#[test]
fn a_query_block_lists_the_notes_it_finds() {
    let (dir, mut s) = vault("query");
    std::fs::write(dir.join("Q.md"), "top\n```query\nalpha\n```\n```query\n/(/\n```\nend\n").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "Q.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    let e = |h: &Harness<'static, App>, b: usize| h.state().editor.embeds_of(b);
    assert_eq!(e(&h, 1).0.first().map(|x| x.0), Some("query"));
    assert!(e(&h, 1).1, "in place of the fence's text");
    assert_eq!(e(&h, 4).0.first().map(|x| x.0), Some("query-error"));
    let short = e(&h, 1).0[0].1.y;
    // A new note it finds shows.
    std::fs::write(dir.join("New.md"), "alpha again\n").unwrap();
    h.state_mut().run("vault.refresh", json!({}));
    h.run();
    assert!(e(&h, 1).0[0].1.y > short, "one row more");
    // In Source mode, its text; while edited, its text with the list under it.
    h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
    h.run();
    assert!(e(&h, 1).0.is_empty());
    h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
    h.state_mut().run("select.set", json!({"anchor": {"block": 2, "off": 0}, "focus": {"block": 2, "off": 0}}));
    h.run();
    assert_eq!(e(&h, 3).0.first().map(|x| x.0), Some("query"));
    assert!(!e(&h, 3).1);
    // A click on a note opens it.
    h.state_mut().run("select.set", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}}));
    h.run();
    let at = h.state().editor.embed_rect(1).unwrap();
    let row = at.left_top() + egui::vec2(12.0, 44.0);
    click(&mut h, row);
    h.run();
    let open = h.state().session.tab.path.clone().unwrap();
    assert!(!open.ends_with("Q.md"), "{open:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Replace across the vault (#6): from the search pane, after saying how much it changes.
#[test]
fn a_search_is_replaced_across_the_vault_after_asking() {
    let (dir, mut s) = vault("replace");
    std::fs::write(dir.join("sub/C.md"), "alpha alpha\n").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("workspace.showSearch", &json!({"query": "alpha"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_label("Replace in Vault").click();
    h.run();
    use egui_kittest::kittest::NodeT;
    let with = |n: &egui_kittest::Node<'_>| n.accesskit_node().placeholder() == Some("Replace with");
    h.get_all_by_role(egui::accesskit::Role::TextInput).find(with).unwrap().focus();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).find(with).unwrap().type_text("beta");
    h.run();
    h.get_by_label("Replace all").click();
    h.run();
    assert!(h.state().confirm_replace.is_some(), "it asks first");
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "# A\nalpha\n");
    let replace = h.get_all_by_label("Replace all").last().unwrap();
    replace.click();
    h.run();
    assert!(h.state().confirm_replace.is_none());
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "# A\nbeta\n");
    assert_eq!(std::fs::read_to_string(dir.join("sub/C.md")).unwrap(), "beta beta\n");
    assert_eq!(h.state().session.status, "Replaced. Matches: 3, notes: 2");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The search pane's options (#29): the query explained, the lines collapsed, the results
/// copied; with nothing typed, the recent searches, one click away.
#[test]
fn the_search_pane_explains_collapses_copies_and_remembers() {
    let (dir, mut s) = vault("search-options");
    s.run("workspace.showSearch", &json!({"query": "alpha"})).unwrap();
    let mut h = harness(s);
    h.run();
    assert!(h.query_by_label("Match text \"alpha\"").is_none());
    h.get_by_label("Explain Search Term").click();
    h.run();
    h.run();
    assert!(h.state().session.options.search.explain);
    h.get_by_label("Match text \"alpha\"");
    // Its lines show, then only the notes.
    assert!(h.query_by_label("alpha").is_some());
    h.get_by_label("Collapse Results").click();
    h.run();
    h.run();
    assert!(h.state().session.options.search.collapsed);
    assert!(h.query_by_label("alpha").is_none(), "no line left");
    h.get_by_label("Copy Search Results").click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "- [[A]]\n"));
    assert!(copied, "{:?}", h.output().platform_output.commands);
    // A result opened: the query is a recent search; with the field emptied, it is offered.
    h.state_mut().session.run("search.recent", &json!({"add": "alpha"})).unwrap();
    h.state_mut().session.run("workspace.showSearch", &json!({"query": ""})).unwrap();
    h.run();
    h.run();
    h.get_by_label("Recent Searches");
    h.get_by_label("alpha").click();
    h.run();
    h.run();
    assert_eq!(h.state().session.search_query, "alpha");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The file explorer lists the vault; a click opens the note; its backlinks show.
#[test]
fn the_explorer_opens_notes_and_the_backlinks_follow() {
    let (dir, s) = vault("explorer");
    let mut h = harness(s);
    h.run();
    h.get_by_label("A").click();
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")));
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
    // The backlinks panel names B (in the explorer too: two "B" rows).
    assert_eq!(h.get_all_by_label("B").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Search the Bookmarks lists the bookmarks that open, after their groups; Enter on one opens
/// it.
#[test]
fn the_bookmarks_are_searched_from_the_palette() {
    let (dir, mut s) = vault("bookmark-search");
    std::fs::write(dir.join("B.md"), "beta").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("bookmark.toggleFile", &json!({"path": "A.md"})).unwrap();
    s.run("bookmark.addGroup", &json!({"title": "Work"})).unwrap();
    s.run("bookmark.toggleFile", &json!({"path": "B.md"})).unwrap();
    s.run("bookmark.move", &json!({"from": 2, "to": 1, "place": "into"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("bookmark.search", json!({}));
    h.run();
    let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone());
    assert_eq!(items, Some(vec!["A".to_string(), "Work › B".to_string()]));
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().expect("the palette's field").type_text("work");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette.is_none());
    assert_eq!(h.state().session.tab.doc.plain_text(), "beta");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The backlinks at a note's foot (Settings › Editor): the notes linking to it, under its
/// text; a click opens one.
#[test]
fn the_backlinks_show_at_the_notes_foot() {
    let dir = temp_root().join(format!("pyrite-ui-foot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("Target.md"), "the target").unwrap();
    std::fs::write(dir.join("sub/Source.md"), "see [[Target]]").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Target.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    // The side panel's backlinks may say it too: one more says it at the foot.
    let before = h.get_all_by_label("Linked mentions").count();
    let sources = h.get_all_by_label("Source").count();
    h.state_mut().run("link.setBacklinksInDocument", json!({"value": true}));
    h.run();
    h.run();
    assert_eq!(h.get_all_by_label("Linked mentions").count(), before + 1);
    assert_eq!(h.get_all_by_label("Source").count(), sources + 1);
    h.get_all_by_label("Source").last().unwrap().click();
    h.run();
    let open = h.state().session.tab.path.clone().unwrap();
    assert!(open.ends_with("sub/Source.md"), "{open:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The search panel's field is a box of the theme's (`sidebar input`, `:focus` while typing)
/// with a magnifier, where it was a bare line of grey text (owner's review, 2026-11-04).
#[test]
fn the_search_field_is_a_box() {
    let (dir, mut s) = vault("search-field");
    s.run("workspace.showSearch", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).click();
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("alpha");
    h.run();
    assert_eq!(h.state().session.search_query, "alpha");
    let look = &mut h.state_mut().look;
    let rest = look.style(&[crate::shell::EXPLORER, Node::new("input")]);
    let focus = look.style(&[crate::shell::EXPLORER, Node::new("input").state(pyrite_engine::style::State::FOCUS)]);
    assert!(rest.has_border() && rest.padding.left > rest.padding.right, "room for the magnifier");
    assert_ne!(rest.border_color.top, focus.border_color.top);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The bookmarks pane shows a group, folds it, and asks for its title when it is new.
#[test]
fn bookmark_groups_show_and_fold() {
    let (dir, mut s) = vault("bookmarks");
    s.run("bookmark.addGroup", &json!({"title": "Work"})).unwrap();
    s.run("bookmark.toggleFile", &json!({"path": "A.md"})).unwrap();
    s.run("bookmark.move", &json!({"from": 1, "to": 0, "place": "into"})).unwrap();
    s.run("workspace.showBookmarks", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    assert!(h.query_by_label("A").is_some());
    h.get_by_label("Work").click();
    h.run();
    assert!(h.query_by_label("A").is_none(), "folded");
    h.get_by_label("Work").click();
    h.run();
    assert!(h.query_by_label("A").is_some(), "unfolded");
    h.get_by_label("New Bookmark Group").click();
    h.run();
    assert!(h.query_by_label("Title").is_some(), "the form asks for its title");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-11-12): every search is in the search pane. Mod+F opens it on the
/// open note; Enter (or F3) selects the next match in the note.
#[test]
fn find_in_file_searches_the_note_in_the_pane_and_enter_goes_to_the_match() {
    let (dir, mut s) = vault("findpane");
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    s.workspace.left_view = pyrite_engine::LeftView::Files;
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    h.run();
    {
        let s = &h.state().session;
        assert_eq!(s.workspace.left_view, pyrite_engine::LeftView::Search);
        assert_eq!(s.search_file.as_ref().map(|f| f.as_str()), Some("A.md"));
    }
    h.input_mut().events.push(egui::Event::Text("alpha".into()));
    h.run();
    h.run();
    assert!(h.query_by_label("Search the Whole Vault").is_some(), "the pane says where it looks");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(h.state().session.selected_text(), "alpha");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A canvas showing the note is among its backlinks, by its name; a click opens the board.
#[test]
fn a_canvas_is_among_the_backlinks() {
    let dir = temp_root().join(format!("pyrite-ui-canvas-backlinks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Target.md"), "the target").unwrap();
    let card = r#"{"id": "f1", "type": "file", "file": "Target.md", "x": 0, "y": 0, "width": 100, "height": 60}"#;
    std::fs::write(dir.join("Board.canvas"), format!(r#"{{"nodes": [{card}], "edges": []}}"#)).unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Target.md"})).unwrap();
    s.run("link.setBacklinksInDocument", &json!({"value": true})).unwrap();
    let mut h = harness(s);
    h.run();
    h.run();
    h.get_all_by_label("Board").last().expect("the board's row").click();
    h.run();
    assert!(h.state().session.tab.canvas.is_some(), "the board opened");
    let _ = std::fs::remove_dir_all(&dir);
}
