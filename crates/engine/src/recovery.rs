//! File recovery (Obsidian's core plugin of that name): snapshots of each note, taken when it
//! is saved (at most one every few minutes) and before Pyrite replaces a version with another
//! (a conflict resolved). They live outside the vault, in the user's cache folder
//! (`recovery/<hash of the file's path>/<unix millis>.md`), are kept a number of days, and any
//! of them can be put back into the note as an edit that Undo takes back.

use std::path::{Path, PathBuf};

use crate::{CmdError, Session, io};

/// The folder under the cache folder.
pub const DIR: &str = "recovery";
/// Most snapshots kept per note (the oldest go first).
pub const MAX_SNAPSHOTS: usize = 500;
/// Where a note's snapshot folder records which file it is about.
const PATH_FILE: &str = ".path";
/// Largest snapshot read back, in bytes.
const MAX_BYTES: usize = pyrite_model::MAX_DOC_BYTES;

/// FNV-1a: a stable name for a file's snapshot folder, for what the cache keeps of a vault.
pub(crate) fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn now_ms() -> u64 {
    crate::clock::system_now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The snapshot folder of `file`, when this session keeps snapshots.
fn dir_of(s: &Session, file: &Path) -> Option<PathBuf> {
    let root = s.snapshots.as_ref()?;
    Some(root.join(format!("{:016x}", hash(&file.to_string_lossy()))))
}

/// One snapshot: its id (when it was taken, Unix milliseconds) and size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// When it was taken.
    pub id: u64,
    /// Its bytes.
    pub size: u64,
}

impl Snapshot {
    /// When it was taken, on the local clock (`YYYY-MM-DD HH:mm:ss`).
    pub fn time(&self) -> String {
        let secs = i64::try_from(self.id / 1000).unwrap_or(0);
        crate::clock::format("YYYY-MM-DD HH:mm:ss", &crate::clock::local(secs))
    }
}

/// The snapshots of `file`, newest first.
pub fn list(s: &Session, file: &Path) -> Vec<Snapshot> {
    let Some(dir) = dir_of(s, file) else { return Vec::new() };
    if !io::is_folder(&s.access, &dir) {
        return Vec::new();
    }
    let mut out: Vec<Snapshot> = io::list_files(&s.access, &dir, MAX_SNAPSHOTS.saturating_mul(2))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, size)| Some(Snapshot { id: name.strip_suffix(".md")?.parse().ok()?, size }))
        .collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.id));
    out
}

/// A snapshot's text.
pub fn read(s: &Session, file: &Path, id: u64) -> Result<String, CmdError> {
    let dir = dir_of(s, file).ok_or_else(|| CmdError::Disabled("this session keeps no snapshots".into()))?;
    let path = dir.join(format!("{id}.md"));
    if !io::exists(&s.access, &path) {
        return Err(CmdError::Params(format!("no snapshot {id} of {}", file.display())));
    }
    io::read_text(&s.access, &path, MAX_BYTES)
}

/// Take a snapshot of `file` with `text`, unless the last one is younger than the interval
/// setting (`force` takes it anyway) or already holds this text. Old ones are dropped. Best
/// effort: the snapshot id, or `None` when none was taken.
pub fn take(s: &Session, file: &Path, text: &str, force: bool) -> Option<u64> {
    let dir = dir_of(s, file)?;
    let now = now_ms();
    let snaps = list(s, file);
    if let Some(last) = snaps.first() {
        let interval = u64::from(s.options.snapshot_minutes).saturating_mul(60_000);
        if !force && now.saturating_sub(last.id) < interval {
            return None;
        }
        if read(s, file, last.id).is_ok_and(|t| t == text) {
            return None;
        }
    }
    // Two in the same millisecond: the next free id.
    let id = snaps.first().map_or(now, |l| now.max(l.id.saturating_add(1)));
    io::write_text(&s.access, &dir.join(format!("{id}.md")), text).ok()?;
    let marker = dir.join(PATH_FILE);
    if !io::exists(&s.access, &marker) {
        let _ = io::write_text(&s.access, &marker, &file.to_string_lossy());
    }
    // Keep the days set, and at most MAX_SNAPSHOTS; the newest always stays.
    let keep_ms = u64::from(s.options.snapshot_days).saturating_mul(86_400_000);
    for (i, old) in list(s, file).iter().enumerate().skip(1) {
        if i >= MAX_SNAPSHOTS || now.saturating_sub(old.id) > keep_ms {
            let _ = io::delete_file(&s.access, &dir.join(format!("{}.md", old.id)));
        }
    }
    Some(id)
}

/// The note's Markdown text, as it would be saved.
pub(crate) fn text_of(doc: &pyrite_model::Document) -> Option<String> {
    pyrite_formats::write(pyrite_formats::Format::Markdown, doc).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Before the first save over `file`: when it has no snapshot yet, the version on disk is
/// kept first (what the note was before Pyrite touched it).
pub(crate) fn before_save(s: &Session, file: &Path) {
    if s.snapshots.is_none() || !list(s, file).is_empty() || !io::exists(&s.access, file) {
        return;
    }
    if let Ok(text) = io::read_text(&s.access, file, MAX_BYTES) {
        take(s, file, &text, true);
    }
}

/// The note at `file` was saved with the session's document: snapshot it (at most one per
/// interval).
pub(crate) fn saved(s: &Session, file: &Path) {
    if s.snapshots.is_some()
        && let Some(text) = text_of(&s.tab.doc)
    {
        take(s, file, &text, false);
    }
}

/// Delete the snapshots of the files under `under` (a vault's folder), or of every file: how
/// many files' histories went. Obsidian's Clear history.
pub fn clear(s: &Session, under: Option<&Path>) -> Result<usize, CmdError> {
    let Some(root) = s.snapshots.as_ref() else { return Ok(0) };
    if !io::is_folder(&s.access, root) {
        return Ok(0);
    }
    let mut cleared = 0;
    for (_, dir) in io::list_folders(&s.access, root)? {
        let file = io::read_text(&s.access, &dir.join(PATH_FILE), 64 * 1024).map(PathBuf::from);
        // A folder that doesn't say whose it is goes only when every history goes.
        let mine = match (under, &file) {
            (None, _) => true,
            (Some(under), Ok(file)) => file.starts_with(under),
            (Some(_), Err(_)) => false,
        };
        if mine {
            io::delete_path(&s.access, &dir)?;
            cleared += 1;
        }
    }
    Ok(cleared)
}

/// A file moved: its snapshots follow it.
pub(crate) fn moved(s: &Session, from: &Path, to: &Path) {
    let (Some(a), Some(b)) = (dir_of(s, from), dir_of(s, to)) else { return };
    if io::is_folder(&s.access, &a) && !io::exists(&s.access, &b) && io::rename_file(&s.access, &a, &b).is_ok() {
        let _ = io::write_text(&s.access, &b.join(PATH_FILE), &to.to_string_lossy());
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Session;
    use crate::model::Document;

    fn setup(name: &str) -> (std::path::PathBuf, Session) {
        let dir = std::env::temp_dir().join(format!("pyrite-recovery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("vault")).unwrap();
        std::fs::write(dir.join("vault/A.md"), "one\n").unwrap();
        let mut s = Session::new(Document::new());
        s.snapshots = Some(dir.join("cache").join(super::DIR));
        s.run("vault.open", &json!({"path": dir.join("vault").to_str().unwrap()})).unwrap();
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        (dir, s)
    }

    /// Clear history (#35, M33): the vault's notes' snapshots go, another vault's stay.
    #[test]
    fn clear_history_deletes_the_vaults_snapshots_only() {
        let (dir, mut s) = setup("clear");
        s.run("recovery.snapshot", &json!({})).unwrap();
        let elsewhere = dir.join("other/B.md");
        assert!(super::take(&s, &elsewhere, "b", true).is_some());
        let r = s.run("recovery.clear", &json!({})).unwrap();
        assert_eq!(r["cleared"], json!(1));
        assert_eq!(s.run("recovery.list", &json!({})).unwrap()["snapshots"], json!([]));
        assert_eq!(super::list(&s, &elsewhere).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Gap #21: saves leave snapshots (one per interval, none for the same text); any of them
    /// comes back as an edit Undo takes back; they follow a rename.
    #[test]
    fn snapshots_are_taken_on_save_and_restored_as_an_edit() {
        let (dir, mut s) = setup("save");
        s.run("recovery.setInterval", &json!({"minutes": 0})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": " two"})).unwrap();
        s.run("file.save", &json!({})).unwrap();
        // The same text again: no new snapshot.
        s.run("recovery.snapshot", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": " three"})).unwrap();
        s.run("file.save", &json!({})).unwrap();
        let r = s.run("recovery.list", &json!({})).unwrap();
        let snaps = r["snapshots"].as_array().unwrap().clone();
        // The note as it was before the first save, then each save.
        assert_eq!(snaps.len(), 3, "{r}");
        assert_eq!(s.run("recovery.show", &json!({"id": snaps[2]["id"]})).unwrap()["text"], json!("one\n"));
        let older = snaps[1]["id"].clone();
        assert_eq!(s.run("recovery.show", &json!({"id": older})).unwrap()["text"], json!("one two\n"));
        s.run("recovery.restore", &json!({"id": older})).unwrap();
        assert_eq!(s.tab.doc.plain_text(), "one two");
        assert!(s.tab.dirty);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.tab.doc.plain_text(), "one two three");

        // A longer interval: saves in between leave no snapshot; a forced one does.
        s.run("recovery.setInterval", &json!({"minutes": 5})).unwrap();
        s.run("text.insert", &json!({"text": " four"})).unwrap();
        s.run("file.save", &json!({})).unwrap();
        assert_eq!(s.run("recovery.list", &json!({})).unwrap()["snapshots"].as_array().map(Vec::len), Some(3));
        s.run("recovery.snapshot", &json!({})).unwrap();
        assert_eq!(s.run("recovery.list", &json!({})).unwrap()["snapshots"].as_array().map(Vec::len), Some(4));

        // Renamed: the history follows.
        s.run("file.rename", &json!({"to": "B.md"})).unwrap();
        assert_eq!(s.run("recovery.list", &json!({})).unwrap()["snapshots"].as_array().map(Vec::len), Some(4));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Resolving a conflict keeps the version it drops as a snapshot.
    #[test]
    fn a_resolved_conflict_keeps_the_dropped_version() {
        let (dir, mut s) = setup("conflict");
        s.run("text.insert", &json!({"text": "mine "})).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let a = dir.join("vault/A.md");
        std::fs::write(&a, "theirs\n").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
        std::fs::File::options().write(true).open(&a).unwrap().set_modified(later).unwrap();
        assert!(s.run("file.save", &json!({})).is_err());
        s.run("file.resolveConflict", &json!({"keep": "disk"})).unwrap();
        let r = s.run("recovery.list", &json!({})).unwrap();
        let id = r["snapshots"][0]["id"].clone();
        assert_eq!(s.run("recovery.show", &json!({"id": id})).unwrap()["text"], json!("mine one\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
