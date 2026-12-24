//! The system's trash, where a deleted file goes when the user chose it (Settings › Files and
//! links › Deleted files, [`crate::options::DeletedLocation::System`]).
//!
//! Linux and the BSDs follow the freedesktop.org Trash specification: the file goes to
//! `$XDG_DATA_HOME/Trash/files/`, with a `.trashinfo` beside it in `info/` naming where it was and
//! when, so the desktop's file manager can put it back. macOS's trash is `~/.Trash`: the file is
//! moved there (the Finder lists it; Put Back, which needs the Finder's own records, doesn't know
//! it). Windows' Recycle Bin is reached only through the system's API, which Pyrite doesn't
//! bind: there the setting is refused. Android and iOS have no trash an app moves files to:
//! there the setting isn't offered (Obsidian's mobile app offers `.trash` and "for good"
//! only), and a vault that chose it on a computer deletes into its `.trash`.

use std::path::{Path, PathBuf};

use crate::fsys as fs;
use crate::options::DeletedLocation;
use crate::{CmdError, FileAccess};

/// The trash of the user's home, where this system has one Pyrite can use.
pub fn home_trash() -> Option<PathBuf> {
    if !supported() {
        return None;
    }
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join(".Trash"));
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".local/share")));
    data.map(|d| d.join("Trash"))
}

/// Whether this platform has a trash Pyrite can move files to.
pub fn supported() -> bool {
    !cfg!(any(target_arch = "wasm32", target_os = "windows", target_os = "android", target_os = "ios"))
}

/// Where a deleted file goes on this platform, by the setting: the vault's `.trash` for the
/// system's trash where there is none (a vault set on a computer, opened on a phone).
pub fn reachable(location: DeletedLocation) -> DeletedLocation {
    match location {
        DeletedLocation::System if !supported() => DeletedLocation::Vault,
        other => other,
    }
}

/// The most names tried in the trash before giving up (`name`, `name 1`, `name 2`…).
const MAX_TRIES: u32 = 10_000;

/// Move `target` (a file or a folder) into the trash `trash`. Its new path.
pub fn put(access: &FileAccess, trash: &Path, target: &Path) -> Result<PathBuf, CmdError> {
    let from = access.check_write(target)?;
    // The trash is outside the vault: a session confined to its folders can't reach it.
    if matches!(access, FileAccess::Confined { .. }) {
        access.check_write(trash)?;
    }
    let name = from.file_name().and_then(|n| n.to_str()).unwrap_or("deleted").to_string();
    if cfg!(target_os = "macos") {
        let (stem, ext) = split(&name);
        crate::io::ensure_folder(access, trash)?;
        let to = crate::io::free_name(trash, stem, ext);
        return crate::io::move_path(access, &from, &to);
    }
    freedesktop(access, trash, &from, &name)
}

/// `name` as stem and extension (a folder or a dotless name has none).
fn split(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

fn failed(e: std::io::Error, what: &Path) -> CmdError {
    CmdError::Failed(format!("the trash: {}: {e}", what.display()))
}

/// The freedesktop.org way: the `.trashinfo` is written first, created exclusively (it reserves
/// the name), then the file moves; a failed move takes its `.trashinfo` back.
fn freedesktop(access: &FileAccess, trash: &Path, from: &Path, name: &str) -> Result<PathBuf, CmdError> {
    let (files, info) = (trash.join("files"), trash.join("info"));
    for dir in [&files, &info] {
        fs::create_dir_all(dir).map_err(|e| failed(e, dir))?;
    }
    let deleted = crate::clock::format("YYYY-MM-DD[T]HH:mm:ss", &crate::clock::now());
    let record = format!("[Trash Info]\nPath={}\nDeletionDate={deleted}\n", encode_path(from));
    let (stem, ext) = split(name);
    let dotted = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    for n in 0..MAX_TRIES {
        let taken = if n == 0 { name.to_string() } else { format!("{stem} {n}{dotted}") };
        let info_file = info.join(format!("{taken}.trashinfo"));
        let to = files.join(&taken);
        if fs::exists(&to) {
            continue;
        }
        match fs::write_new(&info_file, record.as_bytes()) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(failed(e, &info_file)),
        }
        return match crate::io::move_path(access, from, &to) {
            Ok(p) => Ok(p),
            Err(e) => {
                let _ = fs::remove_file(&info_file);
                Err(e)
            }
        };
    }
    Err(CmdError::Failed(format!("the trash has no free name for {name}")))
}

/// Move the file named `name` in the trash `trash` back to `to`, which must be where it was: a
/// program can't bring anything else out of the user's trash (`only_what_was_there_comes_back`).
/// Refused on macOS, whose trash doesn't say where a file was.
pub fn take_back(access: &FileAccess, trash: &Path, name: &str, to: &Path) -> Result<(), CmdError> {
    let info_file = trash.join("info").join(format!("{name}.trashinfo"));
    let info = crate::io::read_text(access, &info_file, MAX_INFO)
        .map_err(|_| CmdError::Failed(format!("the trash doesn't say where `{name}` was")))?;
    let was = info.lines().find_map(|l| l.strip_prefix("Path="));
    if was != Some(encode_path(&as_put(access, to)).as_str()) {
        return Err(CmdError::Failed(format!("`{name}` in the trash wasn't at {}", to.display())));
    }
    if let Some(dir) = to.parent() {
        crate::io::ensure_folder(access, dir)?;
    }
    crate::io::move_path(access, &trash.join("files").join(name), to)?;
    let _ = fs::remove_file(&info_file);
    Ok(())
}

/// `p` as [`put`] wrote it, links followed, whether its folder is still there or not.
fn as_put(access: &FileAccess, p: &Path) -> PathBuf {
    let there = p.ancestors().skip(1).find_map(|a| Some((a, access.check_write(a).ok()?)));
    there.and_then(|(a, full)| Some(full.join(p.strip_prefix(a).ok()?))).unwrap_or_else(|| p.to_path_buf())
}

/// Bytes of a `.trashinfo`, at most.
const MAX_INFO: usize = 64 * 1024;

/// An absolute path as the specification writes it: percent-encoded, `/` kept.
fn encode_path(p: &Path) -> String {
    let text = p.to_string_lossy();
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(all(test, not(target_arch = "wasm32"), not(target_os = "windows"), not(target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn a_file_goes_with_its_record_and_names_never_clash() {
        let dir = std::env::temp_dir().join(format!("pyrite-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (vault, trash) = (dir.join("my vault"), dir.join("Trash"));
        std::fs::create_dir_all(&vault).unwrap();
        for _ in 0..2 {
            std::fs::write(vault.join("a b.md"), "x").unwrap();
            put(&FileAccess::Unrestricted, &trash, &vault.join("a b.md")).unwrap();
        }
        assert!(trash.join("files/a b.md").exists() && trash.join("files/a b 1.md").exists());
        let info = std::fs::read_to_string(trash.join("info/a b 1.md.trashinfo")).unwrap();
        assert!(info.starts_with("[Trash Info]\nPath=/"), "{info}");
        assert!(info.contains("my%20vault/a%20b.md\nDeletionDate=20"), "{info}");
        // Confined to the vault: the trash is out of reach, the file stays.
        std::fs::write(vault.join("c.md"), "x").unwrap();
        let confined = FileAccess::confined(Some(&vault), Some(&vault)).unwrap();
        assert!(put(&confined, &trash, &vault.join("c.md")).is_err());
        assert!(vault.join("c.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_what_was_there_comes_back() {
        let dir = std::env::temp_dir().join(format!("pyrite-trash-back-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (folder, trash) = (dir.join("vault/Choir"), dir.join("Trash"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.md"), "x").unwrap();
        let access = FileAccess::Unrestricted;
        put(&access, &trash, &folder.join("a.md")).unwrap();
        assert!(take_back(&access, &trash, "a.md", &dir.join("vault/b.md")).is_err(), "it was elsewhere");
        assert!(take_back(&access, &trash, "b.md", &folder.join("a.md")).is_err(), "nothing of that name");
        // Its folder went too.
        std::fs::remove_dir(&folder).unwrap();
        take_back(&access, &trash, "a.md", &folder.join("a.md")).unwrap();
        assert_eq!(std::fs::read_to_string(folder.join("a.md")).unwrap(), "x");
        assert!(!trash.join("info/a.md.trashinfo").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
