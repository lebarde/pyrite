//! Bookmarks ([`crate::bookmarks`]) and the random note.

use serde_json::json;

use crate::bookmarks::{self, Item, Place};
use crate::params::{FilePath, NoParams};
use crate::{CmdError, CmdResult, CommandSpec, Session, choice, params};

params! {
    pub struct ToggleFile {
        /// Default: the open note.
        path: Option<FilePath>,
        /// A heading of it.
        heading: Option<String>,
    }
}

params! {
    pub struct Folder {
        /// A folder of the vault.
        path: FilePath,
    }
}

params! {
    pub struct Search {
        /// Default: the search pane's.
        query: Option<String>,
        title: Option<String>,
    }
}

params! {
    pub struct Index {
        /// From bookmark.list.
        index: usize,
    }
}

params! {
    pub struct Rename {
        /// From bookmark.list.
        index: usize,
        /// "": its own name again.
        title: String,
    }
}

choice! {
    /// Where a moved bookmark lands.
    pub enum Landing {
        /// Just before the other one.
        Before = "before",
        /// Just after the other one.
        After = "after",
        /// At the end of the group.
        Into = "into",
    }
}

params! {
    pub struct Move {
        from: usize,
        to: usize,
        /// Default: where bookmark `to` is now (after it when moving down the list).
        place: Option<Landing>,
    }
}

params! {
    pub struct NewGroup {
        title: String,
    }
}

params! {
    pub struct Open {
        /// From bookmark.list.
        index: usize,
        new_tab: Option<bool>,
    }
}

params! {
    pub struct Find {
        /// As `bookmark.search` answers it (its groups' titles first); default: the bookmarks
        /// to choose from.
        bookmark: Option<String>,
        new_tab: Option<bool>,
    }
}

params! {
    pub struct Random {
        /// The same seed picks the same note.
        seed: Option<u64>,
        new_tab: Option<bool>,
    }
}

fn need_vault(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_none() { Some("no vault is open") } else { None }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("bookmark.toggleFile", "Bookmark Current File", "Bookmarks › Edit", toggle_file)
            .note("bookmarks it, or removes the bookmark it has")
            .example(r#"{"path": "My Note.md"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.addHeading", "Bookmark Heading", "Bookmarks › Edit", add_heading)
            .note("the heading at or above the caret, as `Note#Heading`")
            .when(need_vault),
        CommandSpec::new("bookmark.addBlock", "Bookmark Block", "Bookmarks › Edit", add_block)
            .note("the caret's line, as `Note#^id`: the line gains an id if it has none (a heading is bookmarked as one)")
            .when(need_vault),
        CommandSpec::new("bookmark.addFolder", "Bookmark Folder", "Bookmarks › Edit", add_folder)
            .not_in_palette()
            .example(r#"{"path": "Projects"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.addSearch", "Bookmark Search", "Bookmarks › Edit", add_search)
            .example(r#"{"query": "tag:#project", "title": "Projects"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.addGroup", "New Bookmark Group", "Bookmarks › Edit", add_group)
            .note("at the end of the list; bookmark.move puts items in it")
            .example(r#"{"title": "Projects"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.addTabs", "Bookmark All Tabs", "Bookmarks › Edit", add_tabs)
            .note("a new group at the end of the list, holding the file of each tab, in the tabs' order")
            .example(r#"{"title": "Reading"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.remove", "Remove Bookmark", "Bookmarks › Edit", remove)
            .not_in_palette()
            .note("what a group holds stays, in the group's place")
            .example(r#"{"index": 0}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.rename", "Rename Bookmark", "Bookmarks › Edit", rename)
            .not_in_palette()
            .example(r#"{"index": 0, "title": "Start here"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.move", "Move Bookmark", "Bookmarks › Edit", move_item)
            .not_in_palette()
            .note("next to bookmark `to`, or into it (a group)")
            .example(r#"{"from": 0, "to": 1, "place": "into"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.list", "List Bookmarks", "Bookmarks › Navigation", list)
            .note("answers {\"items\": [{\"index\", \"depth\", \"type\": \"file\" | \"folder\" | \"search\" | \"group\", \"path\"?, \"subpath\"?, \"query\"?, \"title\"?, \"count\"?, \"label\"}]}, in reading order: a group, then what it holds")
            .example("{}")
            .when(need_vault)
            .keeps_document(),
        CommandSpec::new("bookmark.open", "Open Bookmark", "Bookmarks › Navigation", open)
            .not_in_palette()
            .note("a note opens, at its heading for a heading; a search shows in the search pane; a folder in the file explorer")
            .example(r#"{"index": 0}"#)
            .when(need_vault)
            .keeps_document(),
        CommandSpec::new("bookmark.search", "Search the Bookmarks", "Bookmarks › Navigation", search)
            .shows(crate::shows::Shows::Picks("bookmark", crate::shows::List::Bookmarks))
            .note("without `bookmark`, answers `bookmarks`, the labels to choose from (the groups' titles first, `Work › Plan`); with it, opens that one as bookmark.open does")
            .example(r#"{"bookmark": "Plan"}"#)
            .when(need_vault)
            .keeps_document(),
        CommandSpec::new("workspace.showBookmarks", "Show Bookmarks", "View › Sidebars", show).keeps_document(),
        CommandSpec::new("nav.openRandomNote", "Open Random Note", "Navigation › Notes", random_note)
            .note("never the open note when there is another")
            .example("{}")
            .when(need_vault)
            .keeps_document(),
    ]
}

fn open_note(s: &Session) -> Option<String> {
    s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p)).map(|n| n.as_str().to_string())
}

fn toggle_file(s: &mut Session, v: ToggleFile) -> CmdResult {
    let path = match v.path.as_deref() {
        Some(p) => pyrite_model::VaultPath::new(p)?.as_str().to_string(),
        None => open_note(s).ok_or_else(|| CmdError::Params("`path` is required when no vault note is open".into()))?,
    };
    let subpath = v.heading.as_deref().filter(|h| !h.is_empty()).map(|h| format!("#{}", h.trim_start_matches('#')));
    let item = Item::File { path, subpath, title: None };
    let added = bookmarks::change(s, |b| match b.position(&item) {
        Some(i) => b.remove(i).map(|()| false),
        None => bookmarks::add(b, item.clone()).map(|_| true),
    })?;
    let mut out = bookmarks::of(s)?.to_json();
    if let Some(o) = out.as_object_mut() {
        o.insert("bookmarked".into(), json!(added));
    }
    Ok(out)
}

/// Bookmark a place of the open note (`#Heading` or `#^id`); bookmarked already, it stays one.
fn add_place(s: &mut Session, subpath: String) -> CmdResult {
    let path = open_note(s).ok_or_else(|| CmdError::Disabled("the note is not in the vault".into()))?;
    let item = Item::File { path, subpath: Some(subpath.clone()), title: None };
    let i = bookmarks::change(s, |b| bookmarks::add(b, item.clone()))?;
    let mut out = bookmarks::of(s)?.to_json();
    if let Some(o) = out.as_object_mut() {
        o.insert("index".into(), json!(i));
        o.insert("subpath".into(), json!(subpath));
    }
    Ok(out)
}

/// Bookmark Heading (Obsidian 1.15.1's "Bookmark heading under cursor"): the heading at or above
/// the caret.
fn add_heading(s: &mut Session, _: NoParams) -> CmdResult {
    let caret = s.tab.sel.focus.block;
    let heading = (0..=caret)
        .rev()
        .find_map(|l| crate::cmd::anchors::heading_of(s, l))
        .ok_or_else(|| CmdError::Disabled("no heading at or above the caret".into()))?;
    add_place(s, format!("#{heading}"))
}

/// Bookmark Block (Obsidian 1.15.1's "Bookmark block under cursor"): the caret's line, by its
/// block id, written on the line if it has none, as Copy Link to Block does.
fn add_block(s: &mut Session, _: NoParams) -> CmdResult {
    open_note(s).ok_or_else(|| CmdError::Disabled("the note is not in the vault".into()))?;
    let line = s.tab.sel.focus.block;
    if let Some(heading) = crate::cmd::anchors::heading_of(s, line) {
        return add_place(s, format!("#{heading}"));
    }
    let id = crate::cmd::anchors::ensure_id(&mut s.tab.doc, line)?;
    add_place(s, format!("#^{id}"))
}

fn add_folder(s: &mut Session, v: Folder) -> CmdResult {
    let path = pyrite_model::VaultPath::new(&v.path)?.as_str().to_string();
    let i = bookmarks::change(s, |b| bookmarks::add(b, Item::Folder { path, title: None }))?;
    let mut out = bookmarks::of(s)?.to_json();
    if let Some(o) = out.as_object_mut() {
        o.insert("index".into(), json!(i));
    }
    Ok(out)
}

fn add_search(s: &mut Session, v: Search) -> CmdResult {
    let query = v.query.as_deref().map_or_else(|| s.search_query.clone(), str::to_string);
    if query.trim().is_empty() {
        return Err(CmdError::Params("`query` has nothing to look for".into()));
    }
    let title = v.title.as_deref().filter(|t| !t.is_empty()).map(str::to_string);
    let i = bookmarks::change(s, |b| bookmarks::add(b, Item::Search { query, title }))?;
    let mut out = bookmarks::of(s)?.to_json();
    if let Some(o) = out.as_object_mut() {
        o.insert("index".into(), json!(i));
    }
    Ok(out)
}

fn add_group(s: &mut Session, v: NewGroup) -> CmdResult {
    let title = v.title.trim().to_string();
    let i = bookmarks::change(s, |b| bookmarks::add(b, Item::Group { title, items: Vec::new() }))?;
    let mut out = bookmarks::of(s)?.to_json();
    if let Some(o) = out.as_object_mut() {
        o.insert("index".into(), json!(i));
    }
    Ok(out)
}

/// A group of the open tabs' files (Obsidian 1.15.1's Bookmark All Tabs), each once; tabs that
/// show no file of the vault (a graph, a new tab) are left out.
fn add_tabs(s: &mut Session, v: NewGroup) -> CmdResult {
    let title = v.title.trim().to_string();
    let mut paths: Vec<String> = Vec::new();
    for tab in s.tabs() {
        let path = tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p)).map(|n| n.as_str().to_string());
        if let Some(path) = path.filter(|p| !paths.contains(p)) {
            paths.push(path);
        }
    }
    if paths.is_empty() {
        return Err(CmdError::Disabled("no tab shows a file of the vault".into()));
    }
    let count = paths.len();
    let items = paths.into_iter().map(|path| Item::File { path, subpath: None, title: None }).collect();
    let i = bookmarks::change(s, |b| {
        if b.len().saturating_add(count).saturating_add(1) > bookmarks::MAX_BOOKMARKS {
            return Err(CmdError::Failed(format!("at most {} bookmarks", bookmarks::MAX_BOOKMARKS)));
        }
        bookmarks::add(b, Item::Group { title, items })
    })?;
    let mut out = bookmarks::of(s)?.to_json();
    if let Some(o) = out.as_object_mut() {
        o.insert("index".into(), json!(i));
        o.insert("added".into(), json!(count));
    }
    Ok(out)
}

fn remove(s: &mut Session, v: Index) -> CmdResult {
    bookmarks::change(s, |b| b.remove(v.index))?;
    Ok(bookmarks::of(s)?.to_json())
}

fn rename(s: &mut Session, v: Rename) -> CmdResult {
    let title = v.title.as_str();
    if title.len() > bookmarks::MAX_TEXT {
        return Err(CmdError::Params(format!("a title takes at most {} bytes", bookmarks::MAX_TEXT)));
    }
    let new = (!title.is_empty()).then(|| title.to_string());
    bookmarks::change(s, |b| match b.get_mut(v.index)? {
        Item::File { title, .. } | Item::Folder { title, .. } | Item::Search { title, .. } => {
            *title = new;
            Ok(())
        }
        Item::Group { title, .. } => {
            *title = new.ok_or_else(|| CmdError::Params("a group needs a title".into()))?;
            Ok(())
        }
    })?;
    Ok(bookmarks::of(s)?.to_json())
}

fn move_item(s: &mut Session, v: Move) -> CmdResult {
    let place = match v.place {
        Some(Landing::Before) => Place::Before,
        Some(Landing::After) => Place::After,
        Some(Landing::Into) => Place::Into,
        None if v.from < v.to => Place::After,
        None => Place::Before,
    };
    bookmarks::change(s, |b| b.move_to(v.from, v.to, place))?;
    Ok(bookmarks::of(s)?.to_json())
}

fn list(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(bookmarks::of(s)?.to_json())
}

fn search(s: &mut Session, v: Find) -> CmdResult {
    let choices = bookmarks::of(s)?.to_choose();
    let Some(wanted) = v.bookmark else {
        let labels: Vec<&str> = choices.iter().map(|(l, _)| l.as_str()).collect();
        return Ok(json!({"bookmarks": labels}));
    };
    let index = choices
        .iter()
        .find(|(l, _)| *l == wanted)
        .map(|(_, i)| *i)
        .ok_or_else(|| CmdError::Params(format!("no bookmark “{wanted}”")))?;
    open(s, Open { index, new_tab: v.new_tab })
}

fn open(s: &mut Session, v: Open) -> CmdResult {
    let item = bookmarks::of(s)?.get(v.index)?.clone();
    let new_tab = v.new_tab == Some(true);
    match item {
        Item::File { path, subpath, .. } => {
            s.run("file.open", &json!({"path": path, "newTab": new_tab}))?;
            if let Some(heading) = subpath.as_deref().map(|h| h.trim_start_matches('#').trim()) {
                // The heading's line, if the note still has it.
                let at =
                    s.tab.doc.blocks.iter().position(|b| {
                        b.kind.heading_level().is_some() && b.text.trim_start_matches('#').trim() == heading
                    });
                if let Some(block) = at {
                    s.run(
                        "select.set",
                        &json!({"anchor": {"block": block, "off": 0}, "focus": {"block": block, "off": 0}}),
                    )?;
                }
            }
            Ok(json!({"opened": path, "subpath": subpath}))
        }
        Item::Folder { path, .. } => {
            s.run("workspace.showFiles", &json!({}))?;
            Ok(json!({"folder": path}))
        }
        Item::Search { query, .. } => {
            s.run("workspace.showSearch", &json!({"query": query}))?;
            Ok(json!({"search": query}))
        }
        Item::Group { title, .. } => Err(CmdError::Params(format!("“{title}” is a group: it doesn't open"))),
    }
}

fn show(s: &mut Session, _: NoParams) -> CmdResult {
    s.workspace.left_view = crate::LeftView::Bookmarks;
    s.workspace.left_sidebar = true;
    Ok(json!({"workspace": s.workspace}))
}

fn random_note(s: &mut Session, v: Random) -> CmdResult {
    let current = open_note(s);
    let notes: Vec<String> = s.graph.notes().filter(|n| n.is_markdown()).map(|n| n.as_str().to_string()).collect();
    let choices: Vec<&String> = notes.iter().filter(|n| Some(*n) != current.as_ref()).collect();
    let choices = if choices.is_empty() { notes.iter().collect() } else { choices };
    if choices.is_empty() {
        return Err(CmdError::Failed("the vault has no notes".into()));
    }
    let seed = v.seed.unwrap_or_else(|| {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_usize(choices.len());
        h.finish()
    });
    // A splitmix64 step spreads close seeds apart.
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let len = u64::try_from(choices.len()).unwrap_or(1).max(1);
    let pick = usize::try_from(z % len).unwrap_or(0);
    let path = choices.get(pick).map(|p| p.to_string()).unwrap_or_default();
    s.run("file.open", &json!({"path": path, "newTab": v.new_tab == Some(true)}))?;
    Ok(json!({"opened": path}))
}
