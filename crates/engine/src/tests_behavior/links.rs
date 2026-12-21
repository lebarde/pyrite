//! Links between notes: following them (creating what is missing), suggestions while typing
//! `[[`, links rewritten on rename and move, mentions, bookmarks, search and the outline.

use super::*;
use pyrite_model::Pos;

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
    assert_eq!(pal.get("count").and_then(serde_json::Value::as_u64), Some(2));

    let _ = std::fs::remove_dir_all(&dir);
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

/// Renaming a note rewrites the links to it, byte for byte elsewhere; the notes open in tabs
/// show the new text; the backlinks follow.
#[test]
fn renaming_a_note_updates_the_links_to_it() {
    let (dir, mut s) = temp_vault("relink");
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    std::fs::write(dir.join("B.md"), "see [[A]], [[ A#Sec | alias ]] and ![[A]]\r\nnot [[Other]]\r\n").unwrap();
    std::fs::write(dir.join("notes/C.md"), "---\nup: \"[[A]]\"\n---\n[[A.md]]\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("files.setUpdateLinks", &json!({"value": true})).unwrap();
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

/// Automatically update internal links off (Obsidian 1.15.1's default): a rename leaves the
/// links and counts them for the window's question; Update Links to Moved Files rewrites them,
/// or forgets them; `updateLinks: false` decides at once, and the next move forgets them.
#[test]
fn a_rename_asks_before_its_links_follow() {
    let (dir, mut s) = vault_of("relink-ask", &[("A.md", "a"), ("B.md", "[[A]] [[A#x]]"), ("C.md", "[a](A.md)")]);
    assert!(!s.options.update_links, "off by default");
    let r = s.run("file.rename", &json!({"from": "A.md", "to": "N.md"})).unwrap();
    assert_eq!(r["linksLeft"], json!({"links": 3, "notes": 2}), "{r}");
    assert_eq!(std::fs::read_to_string(dir.join("B.md")).unwrap(), "[[A]] [[A#x]]", "nothing yet");
    let u = s.run("vault.updateMovedLinks", &json!({})).unwrap();
    assert_eq!((u["links"].as_u64(), u["notes"].as_u64()), (Some(3), Some(2)), "{u}");
    assert_eq!(std::fs::read_to_string(dir.join("B.md")).unwrap(), "[[N]] [[N#x]]");
    assert_eq!(std::fs::read_to_string(dir.join("C.md")).unwrap(), "[a](N.md)");
    // Forgotten when asked to, or by the next move.
    s.run("file.rename", &json!({"from": "N.md", "to": "O.md"})).unwrap();
    s.run("vault.updateMovedLinks", &json!({"update": false})).unwrap();
    assert!(s.run("vault.updateMovedLinks", &json!({})).is_err());
    s.run("file.rename", &json!({"from": "O.md", "to": "P.md"})).unwrap();
    s.run("file.rename", &json!({"from": "C.md", "to": "D.md"})).unwrap();
    assert!(s.run("vault.updateMovedLinks", &json!({})).is_err(), "the next move forgot them");
    // Decided by the call.
    let r = s.run("file.rename", &json!({"from": "B.md", "to": "E.md", "updateLinks": false})).unwrap();
    assert!(r.get("linksLeft").is_none(), "{r}");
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
    s.run("files.setUpdateLinks", &json!({"value": true})).unwrap();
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
    s.run("files.setUpdateLinks", &json!({"value": true})).unwrap();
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

/// The backlinks pane's mentions: linked ones with their lines (and where the links are),
/// unlinked ones (the name or an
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
        json!([{"path": "Coffee.md", "lines": [{"block": 1, "text": "Also [[Rust lang]] here.", "links": [[7, 16]]}]}])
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
/// reordered, opened, in groups; saved in `.pyrite/bookmarks.json`; a moved note's bookmark follows it.
/// A vault from Obsidian brings its list (read, never written). Random note: never the open
/// one, the same seed the same note.
#[test]
fn bookmarks_and_random_note() {
    let (dir, mut s) = temp_vault("bookmarks");
    std::fs::create_dir_all(dir.join(".obsidian")).unwrap();
    std::fs::write(dir.join(".obsidian/bookmarks.json"), r#"{"items":[{"type":"file","path":"A.md"}]}"#).unwrap();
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

/// Groups: a vault from Obsidian brings its groups; items go in and out by `bookmark.move`,
/// one index naming each in reading order; a group doesn't open; removing it keeps what it
/// holds; saved, they come back as they were; a note moved follows inside its group.
#[test]
fn bookmark_groups() {
    let (dir, mut s) = temp_vault("bookmark-groups");
    std::fs::create_dir_all(dir.join(".obsidian")).unwrap();
    std::fs::write(
        dir.join(".obsidian/bookmarks.json"),
        r#"{"items":[{"type":"group","title":"G","items":[{"type":"file","path":"A.md"}]},{"type":"file","path":"B.md"}]}"#,
    )
    .unwrap();
    std::fs::write(dir.join("A.md"), "a\n").unwrap();
    std::fs::write(dir.join("B.md"), "b\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let shape = |s: &mut Session| -> Vec<String> {
        let l = s.run("bookmark.list", &json!({})).unwrap();
        let items = l["items"].as_array().unwrap().iter();
        items.map(|i| format!("{}:{}", i["depth"], i["label"].as_str().unwrap())).collect()
    };
    assert_eq!(shape(&mut s), vec!["0:G", "1:A", "0:B"]);
    let l = s.run("bookmark.list", &json!({})).unwrap();
    assert_eq!((&l["items"][0]["type"], &l["items"][0]["count"]), (&json!("group"), &json!(1)));
    assert!(l["items"][0].get("items").is_none(), "what it holds follows it");
    // Search the Bookmarks: the ones that open, after their groups' titles, a repeated label
    // numbered; the one chosen opens.
    s.run("bookmark.addSearch", &json!({"query": "b", "title": "B"})).unwrap();
    let r = s.run("bookmark.search", &json!({})).unwrap();
    assert_eq!(r["bookmarks"], json!(["G › A", "B", "B (2)"]));
    assert_eq!(s.run("bookmark.search", &json!({"bookmark": "G › A"})).unwrap()["opened"], json!("A.md"));
    assert_eq!(s.run("bookmark.search", &json!({"bookmark": "B (2)"})).unwrap()["search"], json!("b"));
    assert!(s.run("bookmark.search", &json!({"bookmark": "G"})).is_err(), "a group doesn't open");
    s.run("bookmark.remove", &json!({"index": 3})).unwrap();

    let r = s.run("bookmark.addGroup", &json!({"title": "Later"})).unwrap();
    assert_eq!(r["index"], json!(3));
    s.run("bookmark.move", &json!({"from": 2, "to": 3, "place": "into"})).unwrap();
    assert_eq!(shape(&mut s), vec!["0:G", "1:A", "0:Later", "1:B"]);
    s.run("bookmark.move", &json!({"from": 1, "to": 3, "place": "before"})).unwrap();
    assert_eq!(shape(&mut s), vec!["0:G", "0:Later", "1:A", "1:B"]);
    assert!(s.run("bookmark.move", &json!({"from": 0, "to": 3, "place": "into"})).is_err(), "not a group");
    assert!(s.run("bookmark.move", &json!({"from": 1, "to": 2})).is_err(), "not into itself");
    assert!(s.run("bookmark.open", &json!({"index": 1})).is_err(), "a group doesn't open");
    assert!(s.run("bookmark.rename", &json!({"index": 1, "title": ""})).is_err(), "a group has a name");
    s.run("bookmark.rename", &json!({"index": 1, "title": "Soon"})).unwrap();
    assert_eq!(s.run("bookmark.toggleFile", &json!({"path": "B.md"})).unwrap()["bookmarked"], json!(false));
    assert_eq!(shape(&mut s), vec!["0:G", "0:Soon", "1:A"]);

    s.run("file.rename", &json!({"from": "A.md", "to": "A2.md"})).unwrap();
    assert_eq!(s.run("bookmark.list", &json!({})).unwrap()["items"][2]["path"], json!("A2.md"));
    let mut again = Session::new(Document::new());
    again.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(shape(&mut again), vec!["0:G", "0:Soon", "1:A2"]);

    s.run("bookmark.remove", &json!({"index": 1})).unwrap();
    assert_eq!(shape(&mut s), vec!["0:G", "0:A2"], "what the group held stays");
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

/// `link.preview`: a note (without its properties), a heading's section, what isn't saved of
/// the open note, a picture, a name the vault doesn't have, a web page; the link under the
/// caret when no target is given; and it opens nothing.
#[test]
fn a_links_preview_says_what_it_leads_to() {
    let (dir, mut s) = temp_vault("preview");
    std::fs::write(dir.join("A.md"), "---\ntags: [x]\n---\n# One\nfirst\n## Two\nsecond\n# Three\n").unwrap();
    std::fs::write(dir.join("p.png"), [0u8; 4]).unwrap();
    std::fs::write(dir.join("B.md"), "see [[A#Two]] and [site](https://example.org)\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    let preview = |s: &mut Session, p: serde_json::Value| s.run("link.preview", &p).unwrap();

    let a = preview(&mut s, json!({"target": "A"}));
    assert_eq!((&a["kind"], &a["path"]), (&json!("note"), &json!("A.md")));
    assert_eq!(a["text"], json!("# One\nfirst\n## Two\nsecond\n# Three"), "no properties");
    assert_eq!(preview(&mut s, json!({"target": "A#Two"}))["text"], json!("## Two\nsecond"));

    s.run("select.set", &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 6}})).unwrap();
    assert_eq!(preview(&mut s, json!({}))["text"], json!("## Two\nsecond"), "the link under the caret");
    assert_eq!(s.tab.path.as_deref().and_then(|p| p.file_name()?.to_str()), Some("B.md"), "nothing opened");
    assert!(!s.tab.dirty);
    let web = preview(&mut s, json!({"at": {"block": 0, "off": 22}}));
    assert_eq!((&web["kind"], &web["target"]), (&json!("web"), &json!("https://example.org")));

    assert_eq!(preview(&mut s, json!({"target": "p.png"}))["kind"], json!("image"));
    assert_eq!(preview(&mut s, json!({"target": "p.png"}))["path"], json!("p.png"));
    assert_eq!(preview(&mut s, json!({"target": "Nowhere"}))["kind"], json!("missing"));

    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "unsaved"})).unwrap();
    assert!(preview(&mut s, json!({"target": "A"}))["text"].as_str().unwrap().contains("unsaved"));
    let _ = std::fs::remove_dir_all(&dir);
}

fn vault_with(name: &str, notes: &[&str]) -> (std::path::PathBuf, Session) {
    let (dir, s) = temp_vault(name);
    for n in notes {
        std::fs::write(dir.join(n), format!("# {n}\nbody of {n}")).unwrap();
    }
    let mut s = s;
    s.run("vault.refresh", &json!({})).unwrap();
    (dir, s)
}

fn shown(s: &Session) -> String {
    s.tab.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

#[test]
fn back_and_forward_walk_the_notes_a_tab_showed() {
    let (_dir, mut s) = vault_with("road", &["A.md", "B.md", "C.md"]);
    assert_eq!(s.by_shortcut("Mod+Alt+Left").map(|c| c.id), Some("nav.back"));
    assert_eq!(s.by_shortcut("Mod+Alt+Right").map(|c| c.id), Some("nav.forward"));
    // As in a web browser too (the owner's request, 2026-12-21).
    assert_eq!(s.by_shortcut("Alt+Left").map(|c| c.id), Some("nav.back"));
    assert_eq!(s.by_shortcut("Alt+Right").map(|c| c.id), Some("nav.forward"));
    assert!(s.run("nav.back", &json!({})).is_err(), "nowhere to go yet");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let caret = json!({"block": 1, "off": 3});
    s.run("select.set", &json!({"anchor": caret, "focus": caret})).unwrap();
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    s.run("nav.back", &json!({})).unwrap();
    assert_eq!(shown(&s), "B.md");
    s.run("nav.back", &json!({})).unwrap();
    assert_eq!(shown(&s), "A.md");
    assert_eq!(s.tab.sel.focus, Pos::new(1, 3), "the caret comes back where it was");
    assert!(s.run("nav.back", &json!({})).is_err());
    s.run("nav.forward", &json!({})).unwrap();
    s.run("nav.forward", &json!({})).unwrap();
    assert_eq!(shown(&s), "C.md");
    assert!(s.run("nav.forward", &json!({})).is_err());
}

#[test]
fn opening_something_new_clears_the_way_forward() {
    let (_dir, mut s) = vault_with("road-new", &["A.md", "B.md", "C.md"]);
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    s.run("nav.back", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    assert!(s.run("nav.forward", &json!({})).is_err());
    s.run("nav.back", &json!({})).unwrap();
    assert_eq!(shown(&s), "A.md");
}

#[test]
fn each_tab_has_its_own_road() {
    let (_dir, mut s) = vault_with("road-tabs", &["A.md", "B.md", "C.md"]);
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    s.run("file.open", &json!({"path": "C.md", "newTab": true})).unwrap();
    assert!(s.run("nav.back", &json!({})).is_err(), "a new tab starts with no road");
    s.run("workspace.prevTab", &json!({})).unwrap();
    s.run("nav.back", &json!({})).unwrap();
    assert_eq!(shown(&s), "A.md");
}

#[test]
fn a_note_gone_is_passed_over_and_a_renamed_one_followed() {
    let (dir, mut s) = vault_with("road-gone", &["A.md", "B.md", "C.md"]);
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    std::fs::remove_file(dir.join("B.md")).unwrap();
    s.run("nav.back", &json!({})).unwrap();
    assert_eq!(shown(&s), "A.md");
    s.run("file.rename", &json!({"to": "Z.md"})).unwrap();
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    s.run("nav.back", &json!({})).unwrap();
    assert_eq!(shown(&s), "Z.md");
}

#[test]
fn copying_a_block_link_gives_the_line_an_id_once() {
    let (dir, mut s) = vault_with("block-link", &["A.md"]);
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let r = s.run("link.copyBlockLink", &json!({"block": 1})).unwrap();
    let text = r["text"].as_str().unwrap().to_string();
    let line = s.tab.doc.block(1).unwrap().text.clone();
    let id = line.rsplit_once(" ^").unwrap().1.to_string();
    assert_eq!(id.len(), 6);
    assert_eq!(text, format!("[[A#^{id}]]"));
    assert_eq!(s.clipboard, text);
    let again = s.run("link.copyBlockLink", &json!({"block": 1})).unwrap();
    assert_eq!(again["text"].as_str().unwrap(), text, "the id already there is used");
    assert_eq!(s.tab.doc.block(1).unwrap().text, line);
    s.run("edit.undo", &json!({})).unwrap();
    assert!(!s.tab.doc.block(1).unwrap().text.contains('^'), "writing the id is one undo step");
    let _ = dir;
}

#[test]
fn a_block_link_on_a_heading_is_the_headings_and_nothing_takes_an_id_in_code() {
    let (dir, mut s) = vault_with("block-heading", &[]);
    std::fs::write(dir.join("N.md"), "# Plan: [draft] #1\n\n```\ncode\n```\ntext").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "N.md"})).unwrap();
    assert_eq!(s.run("link.copyBlockLink", &json!({"block": 0})).unwrap()["text"], "[[N#Plan: draft 1]]");
    assert_eq!(s.run("link.copyHeadingLink", &json!({"block": 5})).unwrap()["text"], "[[N#Plan: draft 1]]");
    for line in [1, 3] {
        assert!(s.run("link.copyBlockLink", &json!({"block": line})).is_err(), "line {line}");
    }
    assert!(s.run("link.copyBlockLink", &json!({"block": 99})).is_err());
}

#[test]
fn following_a_link_puts_the_caret_on_its_place() {
    let (dir, mut s) = vault_with("anchor", &[]);
    std::fs::write(dir.join("T.md"), "x\n# Sec: a\ny\nline ^id-1\n").unwrap();
    std::fs::write(dir.join("S.md"), "s").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "S.md"})).unwrap();
    s.run("link.followLink", &json!({"target": "T#^id-1"})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(3, 0));
    s.run("link.followLink", &json!({"target": "#Sec: a"})).unwrap();
    assert_eq!(s.tab.sel.focus, Pos::new(1, 0), "in the note itself");
}

fn typing_a_link(s: &mut Session, query: &str) -> serde_json::Value {
    s.run("text.insert", &json!({"text": format!("[[{query}")})).unwrap();
    s.run("link.suggest", &json!({})).unwrap()
}

#[test]
fn a_block_chosen_from_the_list_gets_its_id_in_its_own_note() {
    let (dir, mut s) = vault_with("suggest-block", &[]);
    std::fs::write(dir.join("T.md"), "---\ntitle: x\n---\nalpha line\nbeta line ^kept\n\n```\nnope\n```").unwrap();
    std::fs::write(dir.join("S.md"), "").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "S.md"})).unwrap();
    let r = typing_a_link(&mut s, "T#^line");
    assert_eq!(r["mode"], "block");
    let notes = r["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 2, "frontmatter, blanks and code aren't blocks: {notes:?}");
    let kept = notes.iter().find(|n| n["name"] == "beta line").unwrap();
    assert_eq!(kept["link"], "T#^kept");
    let alpha = notes.iter().find(|n| n["name"] == "alpha line").unwrap();
    s.run("link.completeWikilink", &json!({"target": alpha["link"], "block": alpha["block"]})).unwrap();
    let written = std::fs::read_to_string(dir.join("T.md")).unwrap();
    let id = written.lines().nth(3).unwrap().rsplit_once(" ^").unwrap().1.to_string();
    assert_eq!(s.tab.doc.plain_text(), format!("[[T#^{id}]]"));
    assert!(written.ends_with("beta line ^kept\n\n```\nnope\n```"), "the rest of the file stays: {written:?}");
}

#[test]
fn double_hash_lists_the_headings_of_the_whole_vault() {
    let (dir, mut s) = vault_with("vault-headings", &[]);
    std::fs::write(dir.join("One.md"), "# Budget\n```\n# Budget in code\n```").unwrap();
    std::fs::write(dir.join("Two.md"), "## Budget draft\n# Other").unwrap();
    std::fs::write(dir.join("S.md"), "").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "S.md"})).unwrap();
    let r = typing_a_link(&mut s, "##budget");
    let links: Vec<&str> = r["notes"].as_array().unwrap().iter().map(|n| n["link"].as_str().unwrap()).collect();
    assert_eq!(links.len(), 2, "{links:?}");
    assert!(links.contains(&"One#Budget") && links.contains(&"Two#Budget draft"), "{links:?}");
}

/// A vault of `(path, text)` notes, the first open.
fn vault_of(name: &str, notes: &[(&str, &str)]) -> (std::path::PathBuf, Session) {
    let (dir, mut s) = temp_vault(name);
    for (path, text) in notes {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    s.run("vault.refresh", &json!({})).unwrap();
    if let Some((first, _)) = notes.first() {
        s.run("file.open", &json!({"path": first})).unwrap();
    }
    (dir, s)
}

fn complete(s: &mut Session, target: &str) -> String {
    s.run("text.insert", &json!({"text": "[["})).unwrap();
    s.run("link.completeWikilink", &json!({"target": target})).unwrap();
    s.tab.doc.plain_text()
}

fn suggested(s: &mut Session, query: &str) -> String {
    let r = s.run("link.suggest", &json!({"query": query})).unwrap();
    r["notes"][0]["link"].as_str().unwrap().to_string()
}

#[test]
fn the_new_link_format_names_the_note_as_chosen() {
    let (_d, mut s) =
        vault_of("format", &[("d/e/Here.md", ""), ("d/Up.md", ""), ("d/e/f/Under.md", ""), ("Top.md", "")]);
    assert_eq!(suggested(&mut s, "Up"), "Up", "the shortest by default");
    s.run("files.setNewLinkFormat", &json!({"format": "absolute"})).unwrap();
    assert_eq!(suggested(&mut s, "Up"), "d/Up");
    s.run("files.setNewLinkFormat", &json!({"format": "relative"})).unwrap();
    assert_eq!(suggested(&mut s, "Up"), "../Up");
    assert_eq!(suggested(&mut s, "Under"), "./f/Under");
    assert_eq!(suggested(&mut s, "Top"), "../../Top");
}

#[test]
fn a_relative_wikilink_leads_to_its_note_and_counts_as_a_backlink() {
    let (_d, mut s) = vault_of(
        "relative",
        &[("d/e/Here.md", "[[../Up]]\n[[./f/Under#Sec]]"), ("d/Up.md", "u"), ("d/e/f/Under.md", "x\n# Sec")],
    );
    let r = s.run("link.showBacklinks", &json!({"path": "d/Up.md"})).unwrap();
    assert!(r.to_string().contains("d/e/Here.md"), "{r}");
    s.run("link.followLink", &json!({"at": {"block": 1, "off": 3}})).unwrap();
    assert!(s.tab.path.as_ref().unwrap().ends_with("d/e/f/Under.md"));
    assert_eq!(s.tab.sel.focus, Pos::new(1, 0), "and to its heading");
}

#[test]
fn a_renamed_note_keeps_its_relative_links_leading_to_it() {
    let (dir, mut s) = vault_of("relative-rename", &[("d/e/Here.md", "[[../Up]]"), ("d/Up.md", "u")]);
    s.run("files.setUpdateLinks", &json!({"value": true})).unwrap();
    s.run("file.save", &json!({})).ok();
    s.run("file.open", &json!({"path": "d/Up.md"})).unwrap();
    s.run("file.rename", &json!({"to": "d/Upper.md"})).unwrap();
    let text = std::fs::read_to_string(dir.join("d/e/Here.md")).unwrap();
    assert_eq!(text, "[[d/Upper]]");
}

#[test]
fn off_wikilinks_new_links_are_written_in_markdown_and_still_lead_there() {
    let (_d, mut s) = vault_of("markdown-links", &[("Here.md", ""), ("My Note.md", "x\n# A sec")]);
    s.run("files.setUseWikilinks", &json!({"value": false})).unwrap();
    assert_eq!(complete(&mut s, "My Note#A sec"), "[My Note](My%20Note.md#A%20sec)");
    assert_eq!(s.tab.sel.focus, s.tab.doc.end());
    s.run("link.followLink", &json!({"at": {"block": 0, "off": 3}})).unwrap();
    assert!(s.tab.path.as_ref().unwrap().ends_with("My Note.md"));
    assert_eq!(s.tab.sel.focus, Pos::new(1, 0));
}

#[test]
fn a_copied_link_follows_the_settings() {
    let (_d, mut s) = vault_of("copied-format", &[("sub/N.md", "# Sec")]);
    s.run("files.setUseWikilinks", &json!({"value": false})).unwrap();
    let r = s.run("link.copyHeadingLink", &json!({})).unwrap();
    assert_eq!(r["text"], "[N](N.md#Sec)");
}

#[test]
fn renaming_a_heading_takes_the_links_with_it() {
    let (dir, mut s) = vault_of(
        "rename-heading",
        &[
            ("N.md", "# Old one\nsee [[#Old one]] and [[N#Other]]\n# Other"),
            ("A.md", "[[N#Old one|shown]] [[N]] [[X#Old one]]\n"),
            ("B.md", "[link](N.md#Old%20one)\n"),
            ("X.md", "# Old one"),
        ],
    );
    s.run("link.renameHeading", &json!({"to": "Brand new"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "# Brand new\nsee [[#Brand new]] and [[N#Other]]\n# Other");
    assert_eq!(
        std::fs::read_to_string(dir.join("A.md")).unwrap(),
        "[[N#Brand new|shown]] [[N]] [[X#Old one]]\n",
        "the other note's heading is another heading"
    );
    assert_eq!(std::fs::read_to_string(dir.join("B.md")).unwrap(), "[link](N.md#Brand%20new)\n");
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.tab.doc.plain_text().starts_with("# Old one\nsee [[#Old one]]"), "the note's part is one undo step");
}

/// Rename Heading is the way to rename a heading with its links: they follow even when
/// Automatically update internal links is off (its default).
#[test]
fn renaming_a_heading_takes_the_links_whatever_the_setting() {
    let (dir, mut s) = vault_of("rename-heading-off", &[("N.md", "# Old"), ("A.md", "[[N#Old]]")]);
    s.run("files.setUpdateLinks", &json!({"value": false})).unwrap();
    s.run("link.renameHeading", &json!({"to": "New"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "# New");
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "[[N#New]]");
}

#[test]
fn only_a_heading_can_be_renamed() {
    let (_d, mut s) = vault_of("rename-not-heading", &[("N.md", "text")]);
    assert!(s.run("link.renameHeading", &json!({"to": "x"})).is_err());
}

fn link(s: &mut Session, uri: &str) -> Result<serde_json::Value, crate::CmdError> {
    s.run("uri.handle", &json!({"uri": uri}))
}

#[test]
fn a_link_opens_a_note_and_its_place() {
    let (_d, mut s) = vault_of("uri-open", &[("A.md", ""), ("sub/My Note.md", "x\n# Sec one")]);
    link(&mut s, "pyrite://open?file=My%20Note%23Sec%20one").unwrap();
    assert!(s.tab.path.as_ref().unwrap().ends_with("sub/My Note.md"));
    assert_eq!(s.tab.sel.focus, Pos::new(1, 0));
}

#[test]
fn a_link_only_reaches_what_the_vault_lists() {
    let (dir, mut s) = vault_of("uri-reach", &[("A.md", "a")]);
    let outside = dir.parent().unwrap().join("pyrite-uri-outside.md");
    std::fs::write(&outside, "secret").unwrap();
    for bad in ["../pyrite-uri-outside", "/etc/passwd", "nope"] {
        let uri = format!("pyrite://open?file={}", crate::cmd::file::percent_encode(bad));
        assert!(link(&mut s, &uri).is_err(), "{bad}");
        assert!(s.tab.path.as_ref().unwrap().ends_with("A.md"), "{bad}");
    }
    assert!(link(&mut s, "pyrite://open?vault=not-opened-here").is_err());
    assert!(link(&mut s, "pyrite://format?x=1").is_err());
    let _ = std::fs::remove_file(outside);
}

#[test]
fn a_link_creates_a_new_note_and_never_replaces_one() {
    let (dir, mut s) = vault_of("uri-new", &[("A.md", "a"), ("Taken.md", "precious")]);
    let r = link(&mut s, "pyrite://new?name=Taken&content=from%20a%20link&silent=true").unwrap();
    assert_eq!(r["created"], "Taken 1.md");
    assert_eq!(std::fs::read_to_string(dir.join("Taken.md")).unwrap(), "precious");
    assert_eq!(std::fs::read_to_string(dir.join("Taken 1.md")).unwrap(), "from a link");
    assert!(s.tab.path.as_ref().unwrap().ends_with("A.md"), "silent: nothing opens");
    assert!(s.graph.resolve("Taken 1").is_some(), "the vault knows it");
    link(&mut s, "pyrite://new?file=deep/er/Note&content=x").unwrap();
    assert!(s.tab.path.as_ref().unwrap().ends_with("deep/er/Note.md"));
    assert!(link(&mut s, "pyrite://new?file=../out").is_err());
    assert!(!dir.parent().unwrap().join("out.md").exists());
}

/// `unique` makes a unique note (its content after its template's, a new file always);
/// `choose-vault` asks the window for its vault picker.
#[test]
fn a_link_makes_a_unique_note_or_asks_for_a_vault() {
    let (dir, mut s) = vault_of("uri-unique", &[("A.md", "a")]);
    s.run("tools.setUniqueNote", &json!({"folder": "Inbox"})).unwrap();
    let r = link(&mut s, "pyrite://unique?content=from%20a%20link").unwrap();
    let note = r["note"].as_str().unwrap().to_string();
    assert!(note.starts_with("Inbox/"), "{note}");
    assert_eq!(std::fs::read_to_string(dir.join(&note)).unwrap(), "from a link");
    assert!(!s.tab.dirty);
    assert!(!s.choose_vault);
    let r = link(&mut s, "pyrite://choose-vault").unwrap();
    assert!(r["vaults"].is_array());
    assert!(s.choose_vault);
}

#[test]
fn a_link_cant_change_a_note() {
    let (dir, mut s) = vault_of("uri-change", &[("A.md", "a")]);
    for uri in ["pyrite://new?file=A&content=x&overwrite=true", "pyrite://new?file=A&content=x&append=true"] {
        assert!(link(&mut s, uri).is_err(), "{uri}");
    }
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "a");
}

#[test]
fn a_link_reaches_a_vault_opened_here_by_name() {
    let (other, _) = vault_of("uri-other", &[("B.md", "b")]);
    let (_d, mut s) = vault_of("uri-here", &[("A.md", "a")]);
    let list = other.parent().unwrap().join(format!("pyrite-uri-vaults-{}.json", std::process::id()));
    crate::recent::record(&list, &other).unwrap();
    s.recent_vaults = Some(list.clone());
    let name = other.file_name().unwrap().to_string_lossy().into_owned();
    link(&mut s, &format!("pyrite://open?vault={name}&file=B")).unwrap();
    assert!(s.tab.path.as_ref().unwrap().ends_with("B.md"));
    let _ = std::fs::remove_file(list);
}

#[test]
fn a_callback_runs_only_when_allowed() {
    let (_d, mut s) = vault_of("uri-callback", &[("A.md", "a")]);
    let uri = "pyrite://open?file=A&x-success=https%3A%2F%2Fexample.com%2Fok&x-error=app%3A%2F%2Ffail";
    link(&mut s, uri).unwrap();
    assert_eq!(s.pending_url, None, "off by default");
    s.run("uri.setCallbacks", &json!({"value": true})).unwrap();
    link(&mut s, uri).unwrap();
    assert_eq!(s.pending_url.take().as_deref(), Some("https://example.com/ok"));
    assert!(link(&mut s, "pyrite://open?file=nope&x-error=app%3A%2F%2Ffail").is_err());
    assert_eq!(s.pending_url.take().as_deref(), Some("app://fail"));
    link(&mut s, "pyrite://open?file=A&x-success=javascript%3Aalert(1)").unwrap();
    assert_eq!(s.pending_url, None);
}

#[test]
fn a_link_opened_in_a_new_tab_can_wait_behind() {
    let (_d, mut s) = vault_of("focus-tabs", &[("A.md", ""), ("B.md", "b"), ("C.md", "c")]);
    s.run("link.followLink", &json!({"target": "B", "newTab": true})).unwrap();
    assert_eq!(shown(&s), "B.md", "shown at once by default");
    s.run("workspace.closeTab", &json!({})).unwrap();
    s.run("editor.setFocusNewTabs", &json!({"value": false})).unwrap();
    s.run("link.followLink", &json!({"target": "C", "newTab": true})).unwrap();
    assert_eq!(shown(&s), "A.md", "the note read stays");
    assert_eq!(s.tab_count(), 2);
}

/// A nested tag counts toward its parents, each note once however many of its tags the parent
/// gathers.
#[test]
fn a_parent_tag_counts_each_of_its_notes_once() {
    let (dir, mut s) = temp_vault("tag-parents");
    std::fs::write(dir.join("One.md"), "#a/b #a/c").unwrap();
    std::fs::write(dir.join("Two.md"), "#a #a/b").unwrap();
    std::fs::write(dir.join("Three.md"), "#d").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    let t = s.run("search.tags", &json!({})).unwrap();
    let counts = t["counts"].as_array().unwrap();
    let count = |tag: &str| counts.iter().find(|c| c["tag"] == json!(tag)).map(|c| c["count"].clone());
    assert_eq!(count("a"), Some(json!(2)));
    assert_eq!(count("a/b"), Some(json!(2)));
    assert_eq!(count("a/c"), Some(json!(1)));
    assert_eq!(count("d"), Some(json!(1)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Obsidian 1.15.1, observed: "Bookmark heading under cursor" and "Bookmark block under cursor".
#[test]
fn a_heading_or_a_block_at_the_caret_is_bookmarked_by_its_place() {
    let (dir, mut s) = temp_vault("bookmark-places");
    std::fs::write(dir.join("A.md"), "# A\n## Part\ntext\nmore\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 2, "off": 1}})).unwrap();
    let r = s.run("bookmark.addHeading", &json!({})).unwrap();
    assert_eq!(r["subpath"], json!("#Part"), "the heading above the caret");
    let r = s.run("bookmark.addBlock", &json!({})).unwrap();
    let sub = r["subpath"].as_str().unwrap().to_string();
    let id = sub.strip_prefix("#^").expect("a block's place");
    assert_eq!(s.tab.doc.block(2).unwrap().text, format!("text ^{id}"), "the line takes its id");
    let again = s.run("bookmark.addBlock", &json!({})).unwrap();
    assert_eq!(again["subpath"], json!(sub), "the same id, the same bookmark");
    let labels: Vec<String> = s.run("bookmark.list", &json!({})).unwrap()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["label"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(labels, vec!["A#Part".to_string(), format!("A#^{id}")]);
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}})).unwrap();
    assert_eq!(s.run("bookmark.addBlock", &json!({})).unwrap()["subpath"], json!("#A"), "a heading is its own place");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bookmark All Tabs (1.15.1): a new group holds each tab's file once, in the tabs' order; a
/// tab with no file of the vault is left out; with none, nothing is made.
#[test]
fn all_tabs_are_bookmarked_as_a_group() {
    let (dir, mut s) = temp_vault("bookmark-tabs");
    for n in ["A", "B"] {
        std::fs::write(dir.join(format!("{n}.md")), n).unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(s.run("bookmark.addTabs", &json!({"title": "Reading"})).is_err(), "no file open");
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    s.run("file.open", &json!({"path": "A.md", "newTab": true})).unwrap();
    s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    s.run("workspace.newTab", &json!({})).unwrap();
    let r = s.run("bookmark.addTabs", &json!({"title": "Reading"})).unwrap();
    assert_eq!(r["added"], json!(2));
    let labels: Vec<String> = s.run("bookmark.list", &json!({})).unwrap()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["label"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(labels, ["Reading", "B", "A"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Note Composer: a heading's section goes to a note named after it, a link in its place; a
/// name already taken gets a number, never overwriting; a selection's title is checked.
#[test]
fn a_heading_or_a_selection_is_extracted_to_a_note() {
    let (dir, mut s) = temp_vault("extract");
    std::fs::write(dir.join("Main.md"), "# Main\nintro\n## Plan: v2\nstep one\n### Detail\nmore\n## Next\nend")
        .unwrap();
    std::fs::write(dir.join("Plan v2.md"), "already here").unwrap();
    s.run("file.open", &json!({"path": "Main.md"})).unwrap();
    s.tab.sel = crate::Selection::caret(Pos::new(3, 2));
    let r = s.run("file.extractHeading", &json!({})).unwrap();
    assert_eq!(r["note"], json!("Plan v2 1.md"), "{r}");
    assert_eq!(s.tab.doc.plain_text(), "# Main\nintro\n[[Plan v2 1]]\n## Next\nend");
    assert_eq!(std::fs::read_to_string(dir.join("Plan v2 1.md")).unwrap(), "step one\n### Detail\nmore");
    assert_eq!(std::fs::read_to_string(dir.join("Plan v2.md")).unwrap(), "already here");
    assert!(s.graph.notes().any(|n| n.as_str() == "Plan v2 1.md"), "indexed");
    // Above the first heading: nothing to extract.
    s.tab.sel = crate::Selection::caret(Pos::new(0, 0));
    s.run("text.insert", &json!({"text": "top\n"})).unwrap();
    s.tab.sel = crate::Selection::caret(Pos::new(0, 1));
    assert!(s.run("file.extractHeading", &json!({})).is_err());
    // A selection: its title can't name folders.
    s.tab.sel = crate::Selection { anchor: Pos::new(0, 0), focus: Pos::new(0, 3) };
    assert!(s.run("link.extractSelection", &json!({"title": "../Out"})).is_err());
    s.run("link.extractSelection", &json!({"title": "Top.md"})).unwrap();
    assert!(s.tab.doc.plain_text().starts_with("[[Top]]\n"), "{}", s.tab.doc.plain_text());
    assert_eq!(std::fs::read_to_string(dir.join("Top.md")).unwrap(), "top");
    // Composer Options: the extracted text leaves the note embedded, or nothing.
    s.run("composer.setOptions", &json!({"afterExtract": "embed"})).unwrap();
    s.run("select.text", &json!({"text": "intro"})).unwrap();
    s.run("link.extractSelection", &json!({"title": "Intro"})).unwrap();
    assert!(s.tab.doc.plain_text().contains("\n![[Intro]]\n"), "{}", s.tab.doc.plain_text());
    s.run("composer.setOptions", &json!({"afterExtract": "none"})).unwrap();
    s.run("select.text", &json!({"text": "end"})).unwrap();
    s.run("link.extractSelection", &json!({"title": "End"})).unwrap();
    assert!(s.tab.doc.plain_text().ends_with("## Next\n"), "{}", s.tab.doc.plain_text());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Note Composer's Merge: the open note's text goes at the end of the one chosen (or its start),
/// with the properties it lacks; the links to the merged note lead to the other; the merged
/// note goes where deleted files go, and the other opens.
#[test]
fn a_note_is_merged_into_another() {
    let (dir, mut s) = temp_vault("merge");
    std::fs::write(dir.join("Into.md"), "---\ntitle: Into\n---\n# Into\nmine").unwrap();
    std::fs::write(dir.join("notes/From.md"), "---\ntitle: From\nstatus: draft\n---\n## Part\ntheirs").unwrap();
    std::fs::write(dir.join("Links.md"), "see [[From]] and [[From#Part|part]]").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "notes/From.md"})).unwrap();
    let r = s.run("file.merge", &json!({})).unwrap();
    let files = r["files"].as_array().unwrap();
    assert!(files.contains(&json!("Into.md")) && !files.contains(&json!("notes/From.md")), "{r}");
    assert!(s.run("file.merge", &json!({"path": "notes/From.md"})).is_err(), "not into itself");
    assert!(s.run("file.merge", &json!({"path": "Nope.md"})).is_err());
    let r = s.run("file.merge", &json!({"path": "Into.md"})).unwrap();
    assert_eq!(r["links"]["links"], json!(2), "{r}");
    assert_eq!(
        std::fs::read_to_string(dir.join("Into.md")).unwrap(),
        "---\ntitle: Into\nstatus: draft\n---\n# Into\nmine\n\n## Part\ntheirs"
    );
    assert!(!dir.join("notes/From.md").exists());
    assert_eq!(std::fs::read_to_string(dir.join("Links.md")).unwrap(), "see [[Into]] and [[Into#Part|part]]");
    assert!(s.tab.path.as_ref().unwrap().ends_with("Into.md") && !s.tab.dirty);
    // At the start, under the properties.
    std::fs::write(dir.join("Other.md"), "first").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("composer.setOptions", &json!({"mergeAt": "start"})).unwrap();
    s.run("file.open", &json!({"path": "Other.md"})).unwrap();
    s.run("file.merge", &json!({"path": "Into.md"})).unwrap();
    let text = std::fs::read_to_string(dir.join("Into.md")).unwrap();
    assert!(text.starts_with("---\ntitle: Into\nstatus: draft\n---\nfirst\n\n# Into"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Obsidian 1.12's backlinks from canvases: a canvas whose note card shows a note, or whose
/// text card links to it, is among the note's backlinks, after the notes; it follows the
/// board's changes on the disk.
#[test]
fn canvases_are_among_a_notes_backlinks() {
    let (dir, mut s) = temp_vault("canvas-backlinks");
    std::fs::write(dir.join("Target.md"), "# Target").unwrap();
    std::fs::write(dir.join("Other.md"), "see [[Target]]").unwrap();
    let board = |cards: &str| format!(r#"{{"nodes": [{cards}], "edges": []}}"#);
    let file_card = r#"{"id": "f1", "type": "file", "file": "Target.md", "x": 0, "y": 0, "width": 10, "height": 10}"#;
    let text_card =
        r#"{"id": "t1", "type": "text", "text": "about [[Target|it]]", "x": 0, "y": 0, "width": 10, "height": 10}"#;
    std::fs::write(dir.join("Board.canvas"), board(file_card)).unwrap();
    std::fs::create_dir_all(dir.join("notes/deep")).unwrap();
    std::fs::write(dir.join("notes/deep/Plan.canvas"), board(text_card)).unwrap();
    std::fs::write(dir.join("Empty.canvas"), board("")).unwrap();
    std::fs::write(dir.join("Broken.canvas"), "{not json").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let r = s.run("canvas.backlinks", &json!({"path": "Target.md"})).unwrap();
    assert_eq!(
        r["canvases"],
        json!([{"path": "Board.canvas", "cards": ["f1"]}, {"path": "notes/deep/Plan.canvas", "cards": ["t1"]}])
    );
    let r = s.run("link.showBacklinks", &json!({"path": "Target.md"})).unwrap();
    assert_eq!(
        (&r["backlinks"], &r["canvases"]),
        (&json!(["Other.md"]), &json!(["Board.canvas", "notes/deep/Plan.canvas"]))
    );
    let m = s.run("link.mentions", &json!({"path": "Target.md", "unlinked": false})).unwrap();
    let linked: Vec<&str> = m["linked"].as_array().unwrap().iter().map(|l| l["path"].as_str().unwrap()).collect();
    assert_eq!(linked, ["Other.md", "Board.canvas", "notes/deep/Plan.canvas"]);
    assert_eq!(m["linked"][1]["canvas"], json!(true));
    // The board changed on the disk (another size: the stamp tells): read again.
    std::fs::write(dir.join("Board.canvas"), board(&file_card.replace("Target.md", "Other.md"))).unwrap();
    let r = s.run("canvas.backlinks", &json!({"path": "Target.md"})).unwrap();
    assert_eq!(r["canvases"].as_array().map(Vec::len), Some(1));
    let r = s.run("canvas.backlinks", &json!({"path": "Other.md"})).unwrap();
    assert_eq!(r["canvases"][0]["path"], json!("Board.canvas"));
    // A board deleted from the window goes from the list.
    s.run("file.delete", &json!({"path": "Board.canvas", "permanent": true})).unwrap();
    assert_eq!(s.run("canvas.backlinks", &json!({"path": "Other.md"})).unwrap()["canvases"], json!([]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Obsidian 1.11: a property's value may be a Markdown link, `[text](Note.md)`, as well as a
/// wikilink: it counts among the note's backlinks, follows a rename, and leads to its note.
#[test]
fn markdown_links_in_properties_lead_to_their_notes() {
    let (dir, mut s) = temp_vault("markdown-props");
    std::fs::write(dir.join("notes/B.md"), "b").unwrap();
    std::fs::write(dir.join("notes/Near.md"), "n").unwrap();
    let a = "---\nrelated: \"[Bee](B.md)\"\nmore:\n  - \"[[Near]]\"\n  - \"[x](../Gone.md)\"\n  - \"[site](https://example.com)\"\n  - plain\n---\nbody";
    std::fs::write(dir.join("notes/A.md"), a).unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("files.setUpdateLinks", &json!({"value": true})).unwrap();
    let r = s.run("link.showBacklinks", &json!({"path": "notes/B.md"})).unwrap();
    assert_eq!(r["backlinks"], json!(["notes/A.md"]));
    let links =
        |s: &mut Session| s.run("props.markdownLinks", &json!({"path": "notes/A.md"})).unwrap()["links"].clone();
    assert_eq!(
        links(&mut s),
        json!([
            {"key": "more", "value": "[[Near]]", "path": "notes/Near.md"},
            {"key": "more", "value": "[x](../Gone.md)", "path": null},
            {"key": "more", "value": "[site](https://example.com)", "path": null},
            {"key": "related", "value": "[Bee](B.md)", "path": "notes/B.md"},
        ])
    );
    // The open note's, as edited; then a rename rewrites the link in the property.
    s.run("file.open", &json!({"path": "notes/A.md"})).unwrap();
    assert_eq!(s.run("props.markdownLinks", &json!({})).unwrap()["links"].as_array().map(Vec::len), Some(4));
    s.run("file.rename", &json!({"from": "notes/B.md", "to": "notes/C.md"})).unwrap();
    assert!(std::fs::read_to_string(dir.join("notes/A.md")).unwrap().contains("[Bee](C.md)"));
    assert_eq!(links(&mut s)[3]["path"], json!("notes/C.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Note composer's template (#35, M34), as Obsidian's: the text extracted or merged is poured
/// into it, `{{content}}`, `{{fromTitle}}`, `{{newTitle}}` and the date replaced.
#[test]
fn the_composer_template_wraps_what_is_extracted_or_merged() {
    let (dir, mut s) = temp_vault("composer-template");
    std::fs::create_dir_all(dir.join("Templates")).unwrap();
    std::fs::write(
        dir.join("Templates/Composed.md"),
        "From [[{{fromTitle}}]] to {{newTitle}} on {{date:YYYY}}\n\n{{content}}",
    )
    .unwrap();
    std::fs::write(dir.join("Source.md"), "keep\nmove me").unwrap();
    std::fs::write(dir.join("Into.md"), "mine").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(s.run("composer.setOptions", &json!({"template": "Templates/Composed"})).is_ok());
    s.run("file.open", &json!({"path": "Source.md"})).unwrap();
    s.tab.sel = crate::Selection { anchor: Pos::new(1, 0), focus: Pos::new(1, 7) };
    s.run("link.extractSelection", &json!({"title": "Moved"})).unwrap();
    let year = crate::clock::format("YYYY", &crate::clock::now());
    assert_eq!(
        std::fs::read_to_string(dir.join("Moved.md")).unwrap(),
        format!("From [[Source]] to Moved on {year}\n\nmove me")
    );
    s.run("file.save", &json!({})).unwrap();
    s.run("file.merge", &json!({"path": "Into.md"})).unwrap();
    let merged = std::fs::read_to_string(dir.join("Into.md")).unwrap();
    assert!(merged.starts_with(&format!("mine\n\nFrom [[Source]] to Into on {year}\n\nkeep\n[[Moved]]")), "{merged}");
    // A template that isn't there says so, and nothing moves.
    s.run("composer.setOptions", &json!({"template": "Nope"})).unwrap();
    s.run("file.open", &json!({"path": "Moved.md"})).unwrap();
    assert!(s.run("file.merge", &json!({"path": "Into.md"})).is_err());
    assert!(dir.join("Moved.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Split Note by Headings (owner's request, 2026-12-14, as the community plugin Split by
/// Heading): each `##` part becomes a note in the note's folder, named after its heading, with
/// the text under it, deeper headings included; a link takes its place, the text before the
/// first part and a higher heading stay; a taken name gets a number; one undo puts the note
/// back. `dryRun` lists the notes first, and the level is a setting.
#[test]
fn a_note_splits_into_notes_by_its_headings() {
    let (dir, mut s) = temp_vault("split-headings");
    std::fs::create_dir_all(dir.join("cours")).unwrap();
    let text = "---\ntags: [x]\n---\nIntro\n\n## Bach\nCantates\n### BWV 4\nChrist lag\n\n## Mozart\nRequiem\n\n# Annexe\nfin\n## Bach\nencore";
    std::fs::write(dir.join("cours/Programme.md"), text).unwrap();
    std::fs::write(dir.join("cours/Mozart.md"), "déjà là").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "cours/Programme.md"})).unwrap();
    let dry = s.run("file.splitByHeadings", &json!({"dryRun": true})).unwrap();
    assert_eq!(dry["notes"], json!(["cours/Bach.md", "cours/Mozart 1.md", "cours/Bach 1.md"]));
    assert!(!dir.join("cours/Bach.md").exists(), "a dry run writes nothing");
    s.run("file.splitByHeadings", &json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("cours/Bach.md")).unwrap(), "Cantates\n### BWV 4\nChrist lag");
    assert_eq!(std::fs::read_to_string(dir.join("cours/Mozart 1.md")).unwrap(), "Requiem");
    assert_eq!(std::fs::read_to_string(dir.join("cours/Bach 1.md")).unwrap(), "encore");
    assert_eq!(std::fs::read_to_string(dir.join("cours/Mozart.md")).unwrap(), "déjà là");
    // No heading of the level is left.
    s.run("file.splitByHeadings", &json!({"dryRun": true})).unwrap_err();
    assert_eq!(s.tab.doc.plain_text(), "Intro\n\n[[Bach]]\n\n[[Mozart 1]]\n\n# Annexe\nfin\n[[Bach 1]]");
    s.run("file.save", &json!({})).unwrap();
    assert!(std::fs::read_to_string(dir.join("cours/Programme.md")).unwrap().starts_with("---\ntags: [x]\n---\nIntro"));
    s.run("edit.undo", &json!({})).unwrap();
    let body = text.trim_start_matches("---\ntags: [x]\n---\n");
    assert_eq!(s.tab.doc.plain_text(), body, "one undo puts the note back");
    // The level is a setting; a note without a heading of that level can't be split.
    s.run("composer.setOptions", &json!({"splitLevel": 3})).unwrap();
    assert_eq!(s.run("file.splitByHeadings", &json!({"dryRun": true})).unwrap()["notes"], json!(["cours/BWV 4.md"]));
    assert!(s.run("composer.setOptions", &json!({"splitLevel": 7})).is_err());
    assert!(s.run("file.splitByHeadings", &json!({"level": 5})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
