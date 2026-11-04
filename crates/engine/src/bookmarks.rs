//! Bookmarks: notes, folders, headings and searches kept at hand, in the order the user put
//! them. Saved in `<vault>/.pyrite/bookmarks.json`, in the same shape as the `bookmarks.json`
//! a vault may carry from Obsidian (`{"items": [{"type": "file", "path": …}, …]}`): when the
//! vault has no Pyrite list yet, that one is read (never written), its groups flattened.
//! Loaded on first use for each vault; moving a note or folder moves its bookmarks along.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{CmdError, FileAccess, Session, io};

const FILE: &str = "bookmarks.json";
/// The list a vault brings from Obsidian, read when there is no Pyrite one.
const OBSIDIAN_FILE: &str = ".obsidian/bookmarks.json";
const MAX_BYTES: usize = 512 * 1024;
/// Most bookmarks in a vault.
pub const MAX_BOOKMARKS: usize = 1000;
/// Longest path, query or title kept, in bytes.
pub const MAX_TEXT: usize = 1024;
/// Deepest group nesting read from a file.
const MAX_DEPTH: usize = 8;

/// What a bookmark keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Item {
    /// A note or another file; `subpath` is `#Heading` for a heading.
    File {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subpath: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    Folder {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    Search {
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
}

impl Item {
    /// What the list shows.
    pub fn label(&self) -> String {
        let name = |p: &str| p.rsplit('/').next().unwrap_or(p).strip_suffix(".md").unwrap_or(p).to_string();
        match self {
            Item::File { title: Some(t), .. }
            | Item::Folder { title: Some(t), .. }
            | Item::Search { title: Some(t), .. } => t.clone(),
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
        }
    }
}

/// A vault's bookmarks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bookmarks {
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

/// Read items, flattening groups (`{"type": "group", "items": […]}`) and skipping what isn't
/// understood.
fn read_items(v: &Value, depth: usize, out: &mut Vec<Item>) {
    let Some(list) = v.get("items").and_then(Value::as_array) else { return };
    for it in list {
        if out.len() >= MAX_BOOKMARKS {
            return;
        }
        if it.get("type").and_then(Value::as_str) == Some("group") {
            if depth < MAX_DEPTH {
                read_items(it, depth.saturating_add(1), out);
            }
            continue;
        }
        if let Ok(item) = serde_json::from_value::<Item>(it.clone())
            && item.fits()
        {
            out.push(item);
        }
    }
}

impl Bookmarks {
    /// The list of `root` (empty when it has none or it can't be read), saved in `settings`,
    /// its settings folder (a temporary vault has none).
    pub fn load(access: &FileAccess, root: &Path, settings: Option<PathBuf>) -> Bookmarks {
        let ours = settings.as_ref().map(|d| d.join(FILE)).filter(|f| io::exists(access, f));
        let file = ours.unwrap_or_else(|| root.join(OBSIDIAN_FILE));
        let mut items = Vec::new();
        if io::exists(access, &file)
            && let Ok(text) = io::read_text(access, &file, MAX_BYTES)
            && let Ok(v) = serde_json::from_str::<Value>(&text)
        {
            read_items(&v, 0, &mut items);
        }
        Bookmarks { items, root: Some(root.to_path_buf()), settings }
    }

    fn save(&self, access: &FileAccess) -> Result<(), CmdError> {
        if self.root.is_none() {
            return Err(CmdError::Failed("no vault is open".into()));
        }
        // A temporary vault's bookmarks stay in memory.
        let Some(dir) = &self.settings else { return Ok(()) };
        let text = serde_json::to_string_pretty(&FileOut { items: &self.items })
            .map_err(|e| CmdError::Failed(e.to_string()))?;
        io::write_text(access, &dir.join(FILE), &text).map(|_| ())
    }

    pub fn to_json(&self) -> Value {
        let items: Vec<Value> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let mut v = serde_json::to_value(it).unwrap_or(Value::Null);
                if let Some(o) = v.as_object_mut() {
                    o.insert("index".into(), json!(i));
                    o.insert("label".into(), json!(it.label()));
                }
                v
            })
            .collect();
        json!({"items": items})
    }

    /// A note or folder moved from `from` to `to` (vault paths): its bookmarks follow. Whether
    /// any did.
    fn moved(&mut self, from: &str, to: &str) -> bool {
        let mut changed = false;
        for it in &mut self.items {
            let (Item::File { path, .. } | Item::Folder { path, .. }) = it else { continue };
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
    if let Some(i) = b.items.iter().position(|it| *it == item) {
        return Ok(i);
    }
    if b.items.len() >= MAX_BOOKMARKS {
        return Err(CmdError::Failed(format!("at most {MAX_BOOKMARKS} bookmarks")));
    }
    b.items.push(item);
    Ok(b.items.len().saturating_sub(1))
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

    #[test]
    fn groups_flatten_and_junk_is_skipped() {
        let v: Value = serde_json::from_str(
            r##"{"items": [
                {"type": "file", "ctime": 1, "path": "A.md"},
                {"type": "group", "title": "G", "items": [{"type": "folder", "path": "dir"}, {"type": "search", "query": "tag:x"}]},
                {"type": "file", "path": "B.md", "subpath": "#Part"},
                {"type": "graph"}, {"type": "file"}, {"type": "file", "path": ""}, 42
            ]}"##,
        )
        .unwrap();
        let mut items = Vec::new();
        read_items(&v, 0, &mut items);
        let labels: Vec<String> = items.iter().map(Item::label).collect();
        assert_eq!(labels, vec!["A", "dir", "tag:x", "B#Part"]);
        let mut b = Bookmarks { items, root: None, settings: None };
        assert!(b.moved("dir", "new/dir"));
        assert!(b.moved("A.md", "x/A.md"));
        assert!(!b.moved("di", "z"));
        assert_eq!(b.items.first(), Some(&Item::File { path: "x/A.md".into(), subpath: None, title: None }));
        let deep = format!("{}{}", r#"{"type":"group","items":["#.repeat(100), "]}".repeat(100));
        let mut out = Vec::new();
        read_items(&serde_json::from_str(&format!(r#"{{"items":[{deep}]}}"#)).unwrap_or(Value::Null), 0, &mut out);
    }
}
