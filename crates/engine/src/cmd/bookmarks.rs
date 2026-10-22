//! Bookmarks ([`crate::bookmarks`]) and the random note.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use serde_json::json;

use crate::bookmarks::{self, Item};
use crate::params::{FilePath, NoParams};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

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

params! {
    pub struct Move {
        from: usize,
        to: usize,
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
    pub struct Random {
        /// The same seed picks the same note.
        seed: Option<u64>,
        new_tab: Option<bool>,
    }
}

fn need_vault(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_none() { Some("no vault is open") } else { None }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("bookmark.toggleFile", "Bookmark Current File", "Bookmarks › Edit", toggle_file)
            .note("bookmarks it, or removes the bookmark it has")
            .example(r#"{"path": "My Note.md"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.addFolder", "Bookmark Folder", "Bookmarks › Edit", add_folder)
            .example(r#"{"path": "Projects"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.addSearch", "Bookmark Search", "Bookmarks › Edit", add_search)
            .example(r#"{"query": "tag:#project", "title": "Projects"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.remove", "Remove Bookmark", "Bookmarks › Edit", remove)
            .example(r#"{"index": 0}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.rename", "Rename Bookmark", "Bookmarks › Edit", rename)
            .example(r#"{"index": 0, "title": "Start here"}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.move", "Move Bookmark", "Bookmarks › Edit", move_item)
            .note("its new place in the list")
            .example(r#"{"from": 0, "to": 1}"#)
            .when(need_vault),
        CommandSpec::new("bookmark.list", "List Bookmarks", "Bookmarks › Navigation", list)
            .note("answers {\"items\": [{\"index\", \"type\": \"file\" | \"folder\" | \"search\", \"path\"?, \"subpath\"?, \"query\"?, \"title\"?, \"label\"}]}")
            .example("{}")
            .when(need_vault)
            .pure(),
        CommandSpec::new("bookmark.open", "Open Bookmark", "Bookmarks › Navigation", open)
            .note("a note opens, at its heading for a heading; a search shows in the search pane; a folder in the file explorer")
            .example(r#"{"index": 0}"#)
            .when(need_vault)
            .pure(),
        CommandSpec::new("workspace.showBookmarks", "Show Bookmarks", "View › Sidebars", show).pure(),
        CommandSpec::new("nav.openRandomNote", "Open Random Note", "Navigation › Notes", random_note)
            .note("never the open note when there is another")
            .example("{}")
            .when(need_vault)
            .pure(),
    ]
}

fn in_range(b: &bookmarks::Bookmarks, i: usize) -> Result<usize, CmdError> {
    if i < b.items.len() {
        Ok(i)
    } else {
        Err(CmdError::Params(format!("no bookmark {i} (there are {})", b.items.len())))
    }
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
    let added = bookmarks::change(s, |b| {
        let same = |it: &Item| match (it, &item) {
            (Item::File { path: a, subpath: sa, .. }, Item::File { path: b, subpath: sb, .. }) => a == b && sa == sb,
            _ => false,
        };
        if let Some(i) = b.items.iter().position(same) {
            b.items.remove(i);
            Ok(false)
        } else {
            bookmarks::add(b, item.clone()).map(|_| true)
        }
    })?;
    let mut out = bookmarks::of(s)?.to_json();
    if let Some(o) = out.as_object_mut() {
        o.insert("bookmarked".into(), json!(added));
    }
    Ok(out)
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

fn remove(s: &mut Session, v: Index) -> CmdResult {
    let i = v.index;
    bookmarks::change(s, |b| {
        let i = in_range(b, i)?;
        b.items.remove(i);
        Ok(())
    })?;
    Ok(bookmarks::of(s)?.to_json())
}

fn rename(s: &mut Session, v: Rename) -> CmdResult {
    let i = v.index;
    let title = v.title.as_str();
    if title.len() > bookmarks::MAX_TEXT {
        return Err(CmdError::Params(format!("a title takes at most {} bytes", bookmarks::MAX_TEXT)));
    }
    let new = (!title.is_empty()).then(|| title.to_string());
    bookmarks::change(s, |b| {
        let i = in_range(b, i)?;
        if let Some(Item::File { title, .. } | Item::Folder { title, .. } | Item::Search { title, .. }) =
            b.items.get_mut(i)
        {
            *title = new;
        }
        Ok(())
    })?;
    Ok(bookmarks::of(s)?.to_json())
}

fn move_item(s: &mut Session, v: Move) -> CmdResult {
    let (from, to) = (v.from, v.to);
    bookmarks::change(s, |b| {
        let from = in_range(b, from)?;
        let to = in_range(b, to)?;
        let it = b.items.remove(from);
        b.items.insert(to, it);
        Ok(())
    })?;
    Ok(bookmarks::of(s)?.to_json())
}

fn list(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(bookmarks::of(s)?.to_json())
}

fn open(s: &mut Session, v: Open) -> CmdResult {
    let i = v.index;
    let b = bookmarks::of(s)?;
    let item = b.items.get(in_range(b, i)?).cloned().ok_or_else(|| CmdError::Params("no such bookmark".into()))?;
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
