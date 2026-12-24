//! Bookmarks: notes, folders, headings and searches kept at hand, in the order the user put
//! them, in groups if they like. Saved in `<vault>/.pyrite/bookmarks.json`, in the same shape
//! as the `bookmarks.json` a vault may carry from Obsidian (`{"items": [{"type": "file",
//! "path": …}, {"type": "group", "title": …, "items": […]}, …]}`): when the vault has no
//! Pyrite list yet, that one is read (never written). Loaded on first use for each vault;
//! moving a note or folder moves its bookmarks along.
//!
//! The list is a tree, but callers see it flat: an item's **index** is its rank in reading
//! order, a group coming just before what it holds ([`Bookmarks::to_json`] says each one's
//! depth). So one number names any item, and `bookmark.list` is all a caller needs.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{CmdError, FileAccess, Session, io};

const FILE: &str = "bookmarks.json";
/// The list a vault brings from Obsidian, read when there is no Pyrite one.
const OBSIDIAN_FILE: &str = ".obsidian/bookmarks.json";
const MAX_BYTES: usize = 512 * 1024;
/// Most bookmarks in a vault, groups included.
pub const MAX_BOOKMARKS: usize = 1000;
/// Longest path, query or title kept, in bytes.
pub const MAX_TEXT: usize = 1024;
/// Deepest group nesting: a list read from a file is cut there, a move refused.
const MAX_DEPTH: usize = 8;
/// The name of a group a file gives none.
const UNTITLED_GROUP: &str = "Group";

/// What a bookmark keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Item {
    /// A note or another file; `subpath` is `#Heading` for a heading.
    #[allow(missing_docs)] // `title`, here and below: the name the person gave, else the file's.
    File {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subpath: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// A folder.
    #[allow(missing_docs)]
    Folder {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// A search.
    #[allow(missing_docs)]
    Search {
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// Bookmarks put together, groups included.
    #[allow(missing_docs)]
    Group {
        title: String,
        #[serde(default)]
        items: Vec<Item>,
    },
}

impl Item {
    /// What the list shows.
    pub fn label(&self) -> String {
        let name = |p: &str| {
            let file = p.rsplit('/').next().unwrap_or(p);
            file.strip_suffix(".md").unwrap_or(file).to_string()
        };
        match self {
            Item::File { title: Some(t), .. }
            | Item::Folder { title: Some(t), .. }
            | Item::Search { title: Some(t), .. }
            | Item::Group { title: t, .. } => t.clone(),
            Item::File { path, subpath: Some(sub), .. } => format!("{}{sub}", name(path)),
            Item::File { path, .. } | Item::Folder { path, .. } => name(path),
            Item::Search { query, .. } => query.clone(),
        }
    }

    fn fits(&self) -> bool {
        let short = |s: &str| !s.is_empty() && s.len() <= MAX_TEXT;
        let title_ok = |t: &Option<String>| t.as_deref().is_none_or(|t| t.len() <= MAX_TEXT);
        match self {
            Item::File { path, subpath, title } => short(path) && title_ok(subpath) && title_ok(title),
            Item::Folder { path, title } => short(path) && title_ok(title),
            Item::Search { query, title } => short(query) && title_ok(title),
            Item::Group { title, .. } => short(title),
        }
    }

    /// The items it holds (none for anything but a group).
    fn children(&self) -> &[Item] {
        if let Item::Group { items, .. } = self { items } else { &[] }
    }

    /// How many levels it takes: 1, more for a group holding groups.
    fn height(&self) -> usize {
        self.children().iter().map(Item::height).max().unwrap_or(0).saturating_add(1)
    }

    /// Whether it is the bookmark `other` asks for (a note and heading, whatever its title).
    fn same_bookmark(&self, other: &Item) -> bool {
        match (self, other) {
            (Item::File { path: a, subpath: sa, .. }, Item::File { path: b, subpath: sb, .. }) => a == b && sa == sb,
            _ => self == other,
        }
    }
}

/// Where a moved item lands, next to the item it is moved to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Before it.
    Before,
    /// After it.
    After,
    /// At the end of that group.
    Into,
}

/// An item's address in the tree: its rank among the top items, then in each group down.
type Address = Vec<usize>;

/// A vault's bookmarks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bookmarks {
    /// In the order shown.
    pub items: Vec<Item>,
    /// The vault they were loaded for.
    root: Option<PathBuf>,
    /// Where they are saved: the vault's settings folder; none for a temporary vault (they
    /// live in memory).
    settings: Option<PathBuf>,
}

#[derive(Serialize)]
struct FileOut<'a> {
    items: &'a [Item],
}

/// Read the items under `v`, skipping what isn't understood; `left` counts what the list may
/// still hold ([`MAX_BOOKMARKS`]). The `depth` of a group decides by hand, before serde: a
/// file may nest further than any stack allows.
fn read_items(v: &Value, depth: usize, left: &mut usize) -> Vec<Item> {
    let Some(list) = v.get("items").and_then(Value::as_array) else { return Vec::new() };
    let mut out = Vec::new();
    for it in list {
        if *left == 0 {
            break;
        }
        let item = if it.get("type").and_then(Value::as_str) == Some("group") {
            if depth.saturating_add(1) >= MAX_DEPTH {
                continue;
            }
            let title = it.get("title").and_then(Value::as_str).filter(|t| !t.is_empty());
            *left = left.saturating_sub(1);
            let items = read_items(it, depth.saturating_add(1), left);
            Item::Group { title: title.unwrap_or(UNTITLED_GROUP).to_string(), items }
        } else {
            match serde_json::from_value::<Item>(it.clone()) {
                Ok(item) if item.fits() => {
                    *left = left.saturating_sub(1);
                    item
                }
                _ => continue,
            }
        };
        if item.fits() {
            out.push(item);
        }
    }
    out
}

/// The list a file holds.
fn read_list(v: &Value) -> Vec<Item> {
    let mut left = MAX_BOOKMARKS;
    read_items(v, 0, &mut left)
}

/// Every item under `items` in reading order: its address and the item, `prefix` before each
/// address.
fn walk<'a>(items: &'a [Item], prefix: &Address, out: &mut Vec<(Address, &'a Item)>) {
    for (i, it) in items.iter().enumerate() {
        let mut at = prefix.clone();
        at.push(i);
        out.push((at.clone(), it));
        walk(it.children(), &at, out);
    }
}

impl Bookmarks {
    /// The list of `root` (empty when it has none or it can't be read), saved in `settings`,
    /// its settings folder (a temporary vault has none).
    pub fn load(access: &FileAccess, root: &Path, settings: Option<PathBuf>) -> Bookmarks {
        let ours = settings.as_ref().map(|d| d.join(FILE)).filter(|f| io::exists(access, f));
        let file = ours.unwrap_or_else(|| root.join(OBSIDIAN_FILE));
        // An unreadable file: none, and it is set aside before the list is saved ([`io::write_json`]).
        let items =
            io::read_json::<Value>(access, &file, MAX_BYTES).ok().flatten().map(|v| read_list(&v)).unwrap_or_default();
        Bookmarks { items, root: Some(root.to_path_buf()), settings }
    }

    fn save(&self, access: &FileAccess) -> Result<(), CmdError> {
        if self.root.is_none() {
            return Err(CmdError::Failed("no vault is open".into()));
        }
        // A temporary vault's bookmarks stay in memory.
        let Some(dir) = &self.settings else { return Ok(()) };
        io::write_json::<Value>(access, &dir.join(FILE), MAX_BYTES, &FileOut { items: &self.items }).map(|_| ())
    }

    /// The list in reading order, each item with its `index`, `depth` and `label`; a group
    /// says how many items it holds directly (`count`) and they follow it.
    pub fn to_json(&self) -> Value {
        let items: Vec<Value> = self
            .flat()
            .iter()
            .enumerate()
            .map(|(i, (at, it))| {
                let mut v = serde_json::to_value(it).unwrap_or(Value::Null);
                if let Some(o) = v.as_object_mut() {
                    o.insert("index".into(), json!(i));
                    o.insert("depth".into(), json!(at.len().saturating_sub(1)));
                    o.insert("label".into(), json!(it.label()));
                    if o.remove("items").is_some() {
                        o.insert("count".into(), json!(it.children().len()));
                    }
                }
                v
            })
            .collect();
        json!({"items": items})
    }

    /// The items that open (groups left out), with their index, labelled to be chosen: each
    /// label after its groups' titles (`Work › Plan`), a repeated one numbered (`Plan (2)`).
    pub fn to_choose(&self) -> Vec<(String, usize)> {
        let mut groups: Vec<String> = Vec::new();
        let mut seen: std::collections::HashMap<String, usize> = Default::default();
        let mut out = Vec::new();
        for (i, (at, it)) in self.flat().into_iter().enumerate() {
            groups.truncate(at.len().saturating_sub(1));
            if let Item::Group { title, .. } = it {
                groups.push(title.clone());
                continue;
            }
            let label = groups.iter().map(|g| format!("{g} › ")).collect::<String>() + &it.label();
            let n = seen.entry(label.clone()).or_default();
            *n = n.saturating_add(1);
            out.push((if *n > 1 { format!("{label} ({n})") } else { label }, i));
        }
        out
    }

    /// Every item in reading order, with its address.
    fn flat(&self) -> Vec<(Address, &Item)> {
        let mut out = Vec::new();
        walk(&self.items, &Vec::new(), &mut out);
        out
    }

    /// How many items there are, groups and what they hold included.
    pub fn len(&self) -> usize {
        self.flat().len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn address(&self, index: usize) -> Result<Address, CmdError> {
        let flat = self.flat();
        let count = flat.len();
        flat.into_iter()
            .nth(index)
            .map(|(at, _)| at)
            .ok_or_else(|| CmdError::Params(format!("no bookmark {index} (there are {count})")))
    }

    /// The item at `index` of the reading order.
    pub fn get(&self, index: usize) -> Result<&Item, CmdError> {
        let flat = self.flat();
        let count = flat.len();
        flat.into_iter()
            .nth(index)
            .map(|(_, it)| it)
            .ok_or_else(|| CmdError::Params(format!("no bookmark {index} (there are {count})")))
    }

    /// The list that holds the item at `at`, and its rank there.
    fn holder_mut(&mut self, at: &[usize]) -> Option<(&mut Vec<Item>, usize)> {
        let (rank, parents) = at.split_last()?;
        let mut list = &mut self.items;
        for &i in parents {
            let Some(Item::Group { items, .. }) = list.get_mut(i) else { return None };
            list = items;
        }
        Some((list, *rank))
    }

    /// The item at `index`, to change it.
    pub fn get_mut(&mut self, index: usize) -> Result<&mut Item, CmdError> {
        let at = self.address(index)?;
        let (list, rank) = self.holder_mut(&at).ok_or_else(gone)?;
        list.get_mut(rank).ok_or_else(gone)
    }

    /// Where `same` finds a bookmark in reading order.
    pub fn position(&self, same: &Item) -> Option<usize> {
        self.flat().iter().position(|(_, it)| it.same_bookmark(same))
    }

    /// Remove the item at `index`. What a group holds stays in the list, in the group's
    /// place: removing a heading of the list loses no bookmark.
    pub fn remove(&mut self, index: usize) -> Result<(), CmdError> {
        let at = self.address(index)?;
        let (list, rank) = self.holder_mut(&at).ok_or_else(gone)?;
        if rank >= list.len() {
            return Err(gone());
        }
        if let Item::Group { items, .. } = list.remove(rank) {
            list.splice(rank..rank, items);
        }
        Ok(())
    }

    /// Move the item at `from` next to, or into, the item at `to`.
    pub fn move_to(&mut self, from: usize, to: usize, place: Place) -> Result<(), CmdError> {
        let source = self.address(from)?;
        let mut target = self.address(to)?;
        if target.starts_with(&source) {
            return Err(CmdError::Params("a bookmark can't move into itself".into()));
        }
        let group = self.get(to).map(|it| matches!(it, Item::Group { .. }))?;
        if place == Place::Into && !group {
            return Err(CmdError::Params(format!("bookmark {to} is not a group")));
        }
        let height = self.get(from)?.height();
        let depth = target.len().saturating_sub(1).saturating_add(usize::from(place == Place::Into));
        if depth.saturating_add(height) > MAX_DEPTH {
            return Err(CmdError::Params(format!("groups nest at most {MAX_DEPTH} levels deep")));
        }
        let (list, rank) = self.holder_mut(&source).ok_or_else(gone)?;
        if rank >= list.len() {
            return Err(gone());
        }
        let item = list.remove(rank);
        // Taking it out moved up what came after it in its list, the target (or the group
        // holding the target) among them.
        let level = source.len().saturating_sub(1);
        if target.get(..level) == source.get(..level)
            && let Some(r) = target.get_mut(level)
            && *r > rank
        {
            *r = r.saturating_sub(1);
        }
        match place {
            Place::Into => {
                target.push(usize::MAX);
                let (list, _) = self.holder_mut(&target).ok_or_else(gone)?;
                list.push(item);
            }
            Place::Before | Place::After => {
                let (list, r) = self.holder_mut(&target).ok_or_else(gone)?;
                let r = if place == Place::After { r.saturating_add(1) } else { r };
                list.insert(r.min(list.len()), item);
            }
        }
        Ok(())
    }

    /// A note or folder moved from `from` to `to` (vault paths): its bookmarks follow. Whether
    /// any did.
    fn moved(&mut self, from: &str, to: &str) -> bool {
        follow_move(&mut self.items, from, to)
    }
}

/// [`Bookmarks::moved`], for a list and the groups it holds.
fn follow_move(items: &mut [Item], from: &str, to: &str) -> bool {
    let mut changed = false;
    for it in items {
        let path = match it {
            Item::File { path, .. } | Item::Folder { path, .. } => path,
            Item::Group { items, .. } => {
                changed |= follow_move(items, from, to);
                continue;
            }
            Item::Search { .. } => continue,
        };
        let new = if path == from {
            Some(to.to_string())
        } else {
            path.strip_prefix(from).filter(|r| r.starts_with('/')).map(|r| format!("{to}{r}"))
        };
        if let Some(new) = new {
            *path = new;
            changed = true;
        }
    }
    changed
}

/// The tree changed under an address just read: can't happen, but it isn't worth a panic.
fn gone() -> CmdError {
    CmdError::Failed("the bookmark is gone".into())
}

/// The session's bookmarks, loaded for the open vault if they aren't yet.
pub fn of(s: &mut Session) -> Result<&mut Bookmarks, CmdError> {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Failed("no vault is open".into()))?;
    if s.bookmarks.root.as_deref() != Some(root.as_path()) {
        let settings = s.settings_dir();
        s.bookmarks = Bookmarks::load(&s.access, &root, settings);
    }
    Ok(&mut s.bookmarks)
}

/// Change the list and save it.
pub fn change<T>(s: &mut Session, f: impl FnOnce(&mut Bookmarks) -> Result<T, CmdError>) -> Result<T, CmdError> {
    let access = s.access.clone();
    let b = of(s)?;
    let before = b.items.clone();
    let out = f(b)?;
    if b.items != before {
        b.save(&access)?;
    }
    Ok(out)
}

/// Add an item (at the end), refusing duplicates and a full list.
pub fn add(b: &mut Bookmarks, item: Item) -> Result<usize, CmdError> {
    if !item.fits() {
        return Err(CmdError::Params(format!("a bookmark's path, query and title take 1 to {MAX_TEXT} bytes")));
    }
    let group = matches!(item, Item::Group { .. });
    if !group && let Some(i) = b.flat().iter().position(|(_, it)| **it == item) {
        return Ok(i);
    }
    let count = b.len();
    if count >= MAX_BOOKMARKS {
        return Err(CmdError::Failed(format!("at most {MAX_BOOKMARKS} bookmarks")));
    }
    b.items.push(item);
    Ok(count)
}

/// After a move in the vault (best effort: a list that can't be saved stays in memory).
pub fn moved(s: &mut Session, from: &str, to: &str) {
    if s.vault_root.is_none() {
        return;
    }
    let access = s.access.clone();
    if let Ok(b) = of(s)
        && b.moved(from, to)
    {
        let _ = b.save(&access);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> Item {
        Item::File { path: path.into(), subpath: None, title: None }
    }

    fn group(title: &str, items: Vec<Item>) -> Item {
        Item::Group { title: title.into(), items }
    }

    fn list(items: Vec<Item>) -> Bookmarks {
        Bookmarks { items, root: None, settings: None }
    }

    /// The list in reading order, one word an item, indented by depth.
    fn shape(b: &Bookmarks) -> Vec<String> {
        b.flat().iter().map(|(at, it)| format!("{}{}", ".".repeat(at.len() - 1), it.label())).collect()
    }

    #[test]
    fn groups_are_read_and_junk_is_skipped() {
        let v: Value = serde_json::from_str(
            r##"{"items": [
                {"type": "file", "ctime": 1, "path": "A.md"},
                {"type": "group", "title": "G", "items": [{"type": "folder", "path": "dir"}, {"type": "search", "query": "tag:x"}]},
                {"type": "group", "items": []},
                {"type": "file", "path": "B.md", "subpath": "#Part"},
                {"type": "graph"}, {"type": "file"}, {"type": "file", "path": ""}, 42
            ]}"##,
        )
        .unwrap();
        let mut b = list(read_list(&v));
        assert_eq!(shape(&b), vec!["A", "G", ".dir", ".tag:x", "Group", "B#Part"]);
        assert!(b.moved("dir", "new/dir"));
        assert!(b.moved("A.md", "x/A.md"));
        assert!(!b.moved("di", "z"));
        assert_eq!(b.items.first(), Some(&file("x/A.md")));
        assert_eq!(b.get(2).unwrap(), &Item::Folder { path: "new/dir".into(), title: None });
    }

    #[test]
    fn a_file_cant_nest_or_grow_without_limit() {
        let deep = format!("{}{}", r#"{"type":"group","title":"g","items":["#.repeat(5000), "]}".repeat(5000));
        // (serde_json itself refuses this much nesting; a depth it accepts is cut at ours.)
        let fine = format!("{}{}", r#"{"type":"group","title":"g","items":["#.repeat(60), "]}".repeat(60));
        assert!(serde_json::from_str::<Value>(&format!(r#"{{"items":[{deep}]}}"#)).is_err());
        let v: Value = serde_json::from_str(&format!(r#"{{"items":[{fine}]}}"#)).unwrap();
        let b = list(read_list(&v));
        assert_eq!(b.len(), MAX_DEPTH - 1);
        let many: Vec<Value> =
            (0..MAX_BOOKMARKS * 2).map(|i| json!({"type": "file", "path": format!("{i}.md")})).collect();
        let b = list(read_list(&json!({"items": many})));
        assert_eq!(b.len(), MAX_BOOKMARKS);
    }

    #[test]
    fn the_saved_shape_is_the_read_shape() {
        let b = list(vec![group("G", vec![file("A.md"), group("H", vec![])]), file("B.md")]);
        let text = serde_json::to_string(&FileOut { items: &b.items }).unwrap();
        let again = read_list(&serde_json::from_str(&text).unwrap());
        assert_eq!(again, b.items);
    }

    #[test]
    fn moves_keep_the_tree_right() {
        let start = || list(vec![file("a"), group("G", vec![file("b"), file("c")]), file("d")]);
        assert_eq!(shape(&start()), vec!["a", "G", ".b", ".c", "d"]);
        // Into a group, whose place shifts as the item leaves.
        let mut b = start();
        b.move_to(0, 1, Place::Into).unwrap();
        assert_eq!(shape(&b), vec!["G", ".b", ".c", ".a", "d"]);
        // Out of a group, before and after an item around it.
        let mut b = start();
        b.move_to(2, 4, Place::After).unwrap();
        assert_eq!(shape(&b), vec!["a", "G", ".c", "d", "b"]);
        let mut b = start();
        b.move_to(3, 0, Place::Before).unwrap();
        assert_eq!(shape(&b), vec!["c", "a", "G", ".b", "d"]);
        // Along the same group.
        let mut b = start();
        b.move_to(3, 2, Place::Before).unwrap();
        assert_eq!(shape(&b), vec!["a", "G", ".c", ".b", "d"]);
        let mut b = start();
        b.move_to(2, 3, Place::After).unwrap();
        assert_eq!(shape(&b), vec!["a", "G", ".c", ".b", "d"]);
        // A group moves with what it holds, past an item after it.
        let mut b = start();
        b.move_to(1, 4, Place::After).unwrap();
        assert_eq!(shape(&b), vec!["a", "d", "G", ".b", ".c"]);
        // Never into itself or what it holds, nor into a note.
        let mut b = start();
        assert!(b.move_to(1, 1, Place::Into).is_err());
        assert!(b.move_to(1, 2, Place::Before).is_err());
        assert!(b.move_to(0, 4, Place::Into).is_err());
        assert_eq!(shape(&b), shape(&start()));
    }

    #[test]
    fn a_move_cant_nest_deeper_than_the_limit() {
        let mut tower = group("deep", vec![]);
        for _ in 2..MAX_DEPTH {
            tower = group("deep", vec![tower]);
        }
        // The tower takes MAX_DEPTH - 1 levels: one more group on top still fits, two don't.
        let mut b = list(vec![group("A", vec![group("B", vec![])]), tower]);
        assert!(b.move_to(2, 1, Place::Into).is_err());
        b.move_to(2, 0, Place::Into).unwrap();
        assert_eq!(b.len(), MAX_DEPTH + 1);
    }

    #[test]
    fn removing_a_group_keeps_what_it_holds() {
        let mut b = list(vec![file("a"), group("G", vec![file("b"), group("H", vec![file("c")])]), file("d")]);
        b.remove(1).unwrap();
        assert_eq!(shape(&b), vec!["a", "b", "H", ".c", "d"]);
        b.remove(3).unwrap();
        assert_eq!(shape(&b), vec!["a", "b", "H", "d"]);
        assert!(b.remove(9).is_err());
    }
}
