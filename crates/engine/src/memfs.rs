//! A file system in memory, for the web, with `std::fs`'s names ([`crate::fsys`]). What it holds
//! lasts as long as the page; a [`Store`] set by the web app keeps it beyond that: each change
//! goes through it, and a change it refuses fails, so that a save never seems to work when it
//! didn't (a browser gives a page a few megabytes).
//!
//! A name does here what it does in `std::fs`, whose documentation is the one to read; the few
//! that aren't in it are [`crate::fsys`]'s own.

#![allow(missing_docs)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{Error, ErrorKind, Result};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

/// A change for the [`Store`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change<'a> {
    /// This file now holds these bytes.
    File(&'a Path, &'a [u8]),
    /// This folder was made.
    Folder(&'a Path),
    /// This file or folder is gone.
    Removed(&'a Path),
}

/// What keeps the files between visits.
pub type Store = fn(Change<'_>) -> Result<()>;

#[derive(Clone)]
enum Node {
    Folder,
    File(Rc<Vec<u8>>),
}

#[derive(Clone)]
struct Entry {
    node: Node,
    created: SystemTime,
    modified: SystemTime,
}

thread_local! {
    static TREE: RefCell<BTreeMap<PathBuf, Entry>> = const { RefCell::new(BTreeMap::new()) };
    static STORE: Cell<Option<Store>> = const { Cell::new(None) };
}

fn missing(p: &Path) -> Error {
    Error::new(ErrorKind::NotFound, format!("{}: no such file or folder", p.display()))
}

fn keep(change: Change<'_>) -> Result<()> {
    STORE.with(Cell::get).map_or(Ok(()), |store| store(change))
}

/// `p` without `.` and `..`, from the root.
fn clean(p: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => out.push(name),
            _ => {}
        }
    }
    out
}

fn entry(p: &Path) -> Option<Entry> {
    let p = clean(p);
    if p == Path::new("/") {
        let now = crate::clock::system_now();
        return Some(Entry { node: Node::Folder, created: now, modified: now });
    }
    TREE.with(|t| t.borrow().get(&p).cloned())
}

/// Keep changes from now on with `store`.
pub fn set_store(store: Store) {
    STORE.with(|s| s.set(Some(store)));
}

/// Put back a file kept by the [`Store`]: no change for it.
pub fn restore_file(p: &Path, bytes: Vec<u8>) {
    let p = clean(p);
    restore_folders(&p);
    let now = crate::clock::system_now();
    let entry = Entry { node: Node::File(Rc::new(bytes)), created: now, modified: now };
    TREE.with(|t| t.borrow_mut().insert(p, entry));
}

/// Put back the folders down to `p` (not `p` itself, unless it is called with a child of it).
fn restore_folders(p: &Path) {
    let now = crate::clock::system_now();
    for a in p.ancestors().skip(1).filter(|a| *a != Path::new("/") && !a.as_os_str().is_empty()) {
        let folder = Entry { node: Node::Folder, created: now, modified: now };
        TREE.with(|t| {
            t.borrow_mut().entry(a.to_path_buf()).or_insert(folder);
        });
    }
}

/// Put back a folder kept by the [`Store`].
pub fn restore_folder(p: &Path) {
    restore_folders(&clean(p).join("x"));
}

/// A page has no current folder: paths start from the root. (`Path::is_absolute` says no to
/// every path on this target, so even `/vault` comes here.)
pub fn current_dir() -> Result<PathBuf> {
    Ok(PathBuf::from("/"))
}

/// A page has no process number, and asking panics; it is alone in its memory anyway.
pub fn process_id() -> u32 {
    0
}

pub fn exists(p: &Path) -> bool {
    entry(p).is_some()
}

pub fn is_dir(p: &Path) -> bool {
    matches!(entry(p).map(|e| e.node), Some(Node::Folder))
}

pub fn is_file(p: &Path) -> bool {
    matches!(entry(p).map(|e| e.node), Some(Node::File(_)))
}

#[derive(Clone, Copy, Debug)]
pub struct FileType {
    folder: bool,
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.folder
    }
    pub fn is_file(&self) -> bool {
        !self.folder
    }
    pub fn is_symlink(&self) -> bool {
        false
    }
}

#[derive(Clone, Debug)]
pub struct Metadata {
    kind: FileType,
    len: u64,
    created: SystemTime,
    modified: SystemTime,
}

impl Metadata {
    pub fn is_dir(&self) -> bool {
        self.kind.folder
    }
    pub fn is_file(&self) -> bool {
        !self.kind.folder
    }
    // (`std::fs::Metadata`'s methods: it has no `is_empty`, and neither does this.)
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn file_type(&self) -> FileType {
        self.kind
    }
    pub fn modified(&self) -> Result<SystemTime> {
        Ok(self.modified)
    }
    pub fn created(&self) -> Result<SystemTime> {
        Ok(self.created)
    }
}

fn metadata_of(e: &Entry) -> Metadata {
    let (folder, len) = match &e.node {
        Node::Folder => (true, 0),
        Node::File(b) => (false, b.len() as u64),
    };
    Metadata { kind: FileType { folder }, len, created: e.created, modified: e.modified }
}

pub fn metadata(p: impl AsRef<Path>) -> Result<Metadata> {
    let p = p.as_ref();
    entry(p).map(|e| metadata_of(&e)).ok_or_else(|| missing(p))
}

pub fn symlink_metadata(p: impl AsRef<Path>) -> Result<Metadata> {
    metadata(p)
}

pub fn canonicalize(p: impl AsRef<Path>) -> Result<PathBuf> {
    let p = p.as_ref();
    if exists(p) { Ok(clean(p)) } else { Err(missing(p)) }
}

pub fn read(p: impl AsRef<Path>) -> Result<Vec<u8>> {
    let p = p.as_ref();
    match entry(p).map(|e| e.node) {
        Some(Node::File(b)) => Ok(b.as_ref().clone()),
        Some(Node::Folder) => Err(Error::new(ErrorKind::IsADirectory, format!("{}: a folder", p.display()))),
        None => Err(missing(p)),
    }
}

pub fn read_head(p: &Path, max: usize) -> Result<Vec<u8>> {
    let mut bytes = read(p)?;
    bytes.truncate(max);
    Ok(bytes)
}

pub fn write(p: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> Result<()> {
    let p = clean(p.as_ref());
    let bytes = bytes.as_ref();
    let parent = p.parent().ok_or_else(|| missing(&p))?;
    if !is_dir(parent) {
        return Err(missing(parent));
    }
    if is_dir(&p) {
        return Err(Error::new(ErrorKind::IsADirectory, format!("{}: a folder", p.display())));
    }
    keep(Change::File(&p, bytes))?;
    let now = crate::clock::system_now();
    let created = entry(&p).map_or(now, |e| e.created);
    let new = Entry { node: Node::File(Rc::new(bytes.to_vec())), created, modified: now };
    TREE.with(|t| t.borrow_mut().insert(p, new));
    Ok(())
}

pub fn write_new(p: &Path, bytes: &[u8]) -> Result<()> {
    if exists(p) {
        return Err(Error::new(ErrorKind::AlreadyExists, format!("{}: already there", p.display())));
    }
    write(p, bytes)
}

pub fn write_new_secret(p: &Path, bytes: &[u8]) -> Result<()> {
    write_new(p, bytes)
}

pub fn create_dir(p: impl AsRef<Path>) -> Result<()> {
    let p = clean(p.as_ref());
    if exists(&p) {
        return Err(Error::new(ErrorKind::AlreadyExists, format!("{}: already there", p.display())));
    }
    if !p.parent().is_some_and(is_dir) {
        return Err(missing(&p));
    }
    keep(Change::Folder(&p))?;
    let now = crate::clock::system_now();
    let new = Entry { node: Node::Folder, created: now, modified: now };
    TREE.with(|t| t.borrow_mut().insert(p, new));
    Ok(())
}

pub fn create_dir_all(p: impl AsRef<Path>) -> Result<()> {
    let p = clean(p.as_ref());
    let chain: Vec<PathBuf> = p.ancestors().take_while(|a| !exists(a)).map(Path::to_path_buf).collect();
    chain.iter().rev().try_for_each(create_dir)
}

/// Everything at or under `p`, deepest last.
fn subtree(p: &Path) -> Vec<(PathBuf, Entry)> {
    TREE.with(|t| {
        let t = t.borrow();
        t.range(p.to_path_buf()..).take_while(|(k, _)| k.starts_with(p)).map(|(k, v)| (k.clone(), v.clone())).collect()
    })
}

pub fn remove_file(p: impl AsRef<Path>) -> Result<()> {
    let p = clean(p.as_ref());
    if !is_file(&p) {
        return Err(missing(&p));
    }
    keep(Change::Removed(&p))?;
    TREE.with(|t| t.borrow_mut().remove(&p));
    Ok(())
}

pub fn remove_dir_all(p: impl AsRef<Path>) -> Result<()> {
    let p = clean(p.as_ref());
    if !is_dir(&p) {
        return Err(missing(&p));
    }
    for (path, _) in subtree(&p).into_iter().rev() {
        keep(Change::Removed(&path))?;
        TREE.with(|t| t.borrow_mut().remove(&path));
    }
    Ok(())
}

pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<()> {
    let (from, to) = (clean(from.as_ref()), clean(to.as_ref()));
    if !exists(&from) {
        return Err(missing(&from));
    }
    if !to.parent().is_some_and(is_dir) {
        return Err(missing(&to));
    }
    if from == to {
        return Ok(());
    }
    // The new place first: a store that refuses leaves the old one whole.
    let moved = subtree(&from);
    for (path, e) in &moved {
        // (`clean`: joining an empty rest would end the path with a `/`.)
        let new = path.strip_prefix(&from).map_or_else(|_| to.clone(), |r| clean(&to.join(r)));
        match &e.node {
            Node::File(b) => keep(Change::File(&new, b))?,
            Node::Folder => keep(Change::Folder(&new))?,
        }
        TREE.with(|t| t.borrow_mut().insert(new, e.clone()));
    }
    for (path, _) in moved.iter().rev() {
        keep(Change::Removed(path))?;
        TREE.with(|t| t.borrow_mut().remove(path));
    }
    Ok(())
}

pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<u64> {
    let bytes = read(from)?;
    write(to, &bytes)?;
    Ok(bytes.len() as u64)
}

/// An entry of a folder.
#[derive(Clone, Debug)]
pub struct DirEntry {
    path: PathBuf,
    meta: Metadata,
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }
    pub fn file_name(&self) -> OsString {
        self.path.file_name().map(OsString::from).unwrap_or_default()
    }
    pub fn file_type(&self) -> Result<FileType> {
        Ok(self.meta.kind)
    }
    pub fn metadata(&self) -> Result<Metadata> {
        Ok(self.meta.clone())
    }
}

pub fn read_dir(p: impl AsRef<Path>) -> Result<std::vec::IntoIter<Result<DirEntry>>> {
    let p = clean(p.as_ref());
    if !is_dir(&p) {
        return Err(missing(&p));
    }
    let all: Vec<(PathBuf, Metadata)> = TREE.with(|t| {
        let t = t.borrow();
        let children = t.iter().filter(|(k, _)| k.parent() == Some(p.as_path()));
        children.map(|(k, v)| (k.clone(), metadata_of(v))).collect()
    });
    let entries: Vec<Result<DirEntry>> = all.into_iter().map(|(path, meta)| Ok(DirEntry { path, meta })).collect();
    Ok(entries.into_iter())
}

/// A memory file system has no rights: a folder like another.
pub fn create_private_dir(p: &Path) -> std::io::Result<()> {
    create_dir_all(p)
}

/// A memory file system has no rights to keep.
pub fn keep_permissions(_from: &Path, _to: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn folders_and_files_behave_as_on_a_disk() {
        create_dir_all("/v/sub/deep").unwrap();
        write("/v/a.md", "one").unwrap();
        assert_eq!(read("/v/./sub/../a.md").unwrap(), b"one");
        assert_eq!(read_head(Path::new("/v/a.md"), 2).unwrap(), b"on");
        assert!(write("/nowhere/a.md", "x").is_err(), "the folder must be there");
        assert!(write("/v/sub", "x").is_err(), "a folder isn't a file");
        assert!(write_new(Path::new("/v/a.md"), b"x").is_err());
        assert!(is_dir(Path::new("/v/sub")) && is_file(Path::new("/v/a.md")) && exists(Path::new("/")));

        let created = metadata("/v/a.md").unwrap().created().unwrap();
        write("/v/a.md", "changed").unwrap();
        let m = metadata("/v/a.md").unwrap();
        assert_eq!((m.len(), m.created().unwrap()), (7, created), "a file keeps its birth");

        rename("/v/a.md", "/v/sub/b.md").unwrap();
        assert!(!exists(Path::new("/v/a.md")));
        rename("/v/sub", "/v/moved").unwrap();
        assert_eq!(read("/v/moved/b.md").unwrap(), b"changed");
        assert!(is_dir(Path::new("/v/moved/deep")) && !exists(Path::new("/v/sub")));
        assert!(rename("/v/gone", "/v/x").is_err());
        assert!(rename("/v/moved/b.md", "/none/x").is_err());

        let names: Vec<_> = read_dir("/v/moved").unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names, ["b.md", "deep"].map(OsString::from));
        assert!(read_dir("/v/moved/b.md").is_err());
        copy("/v/moved/b.md", "/v/c.md").unwrap();
        remove_dir_all("/v/moved").unwrap();
        assert!(!exists(Path::new("/v/moved/b.md")) && exists(Path::new("/v/c.md")));
        remove_file("/v/c.md").unwrap();
        assert!(remove_file("/v/c.md").is_err());
        assert_eq!(canonicalize("/v/../v").unwrap(), Path::new("/v"));
        assert!(canonicalize("/nowhere").is_err());
    }

    /// Each change reaches the store; a change it refuses doesn't happen.
    #[test]
    fn a_store_sees_changes_and_can_refuse_them() {
        static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn store(c: Change<'_>) -> Result<()> {
            if let Change::File(p, _) = c
                && p.ends_with("full.md")
            {
                return Err(Error::new(ErrorKind::StorageFull, "quota"));
            }
            SEEN.lock().unwrap().push(format!("{c:?}"));
            Ok(())
        }
        set_store(store);
        create_dir("/s").unwrap();
        write("/s/a.md", "x").unwrap();
        remove_file("/s/a.md").unwrap();
        assert_eq!(SEEN.lock().unwrap().len(), 3);
        assert!(write("/s/full.md", "x").is_err());
        assert!(!exists(Path::new("/s/full.md")), "what wasn't kept isn't there");

        write("/s/a.md", "x").unwrap();
        rename("/s/a.md", "/s/b.md").unwrap();
        let kept = SEEN.lock().unwrap().join(" ");
        assert!(kept.contains("b.md") && !kept.contains("b.md/"), "{kept}");

        restore_file(Path::new("/r/s/b.md"), b"back".to_vec());
        restore_folder(Path::new("/empty"));
        assert_eq!(read("/r/s/b.md").unwrap(), b"back");
        assert!(is_dir(Path::new("/empty")));
    }
}
