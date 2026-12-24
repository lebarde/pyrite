//! File I/O dispatch: the only place in the engine that touches the file system (a test keeps
//! command modules from doing it on their own). Paths are checked against the session's
//! [`FileAccess`]; saves are atomic (temporary sibling, sync, rename): a failed save never
//! damages the previous file.

use crate::fsys as fs;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use pyrite_formats::{Format, MAX_INPUT_BYTES};
use pyrite_model::{Document, MAX_FOLDER_DEPTH, VaultItem, VaultPath};

use crate::CmdError;
use crate::options::FileSort;

/// What files commands may read and write.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum FileAccess {
    /// The desktop app and the CLI: the user's own rights.
    #[default]
    Unrestricted,
    /// Agents: only below these roots (canonical); `None` grants nothing.
    #[allow(missing_docs)]
    Confined { read: Option<PathBuf>, write: Option<PathBuf> },
}

impl FileAccess {
    /// Nothing to read, nothing to write: the tests' sessions, which must not touch anyone's files.
    pub fn deny_all() -> Self {
        FileAccess::Confined { read: None, write: None }
    }

    /// Confine to existing folders (made canonical, so links can't lead out).
    pub fn confined(read: Option<&Path>, write: Option<&Path>) -> Result<Self, String> {
        let canon = |p: &Path| -> Result<PathBuf, String> {
            let c = fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()))?;
            if fs::is_dir(&c) { Ok(c) } else { Err(format!("{}: not a folder", p.display())) }
        };
        Ok(FileAccess::Confined { read: read.map(canon).transpose()?, write: write.map(canon).transpose()? })
    }

    /// The real path of `p` if it may be read. Links are followed first: what counts is where the file
    /// is, not what it is called.
    pub fn check_read(&self, p: &Path) -> Result<PathBuf, CmdError> {
        self.check(p, true)
    }

    /// The real path of `p` if it may be written; the file may not exist yet, its folder must be allowed.
    pub fn check_write(&self, p: &Path) -> Result<PathBuf, CmdError> {
        self.check(p, false)
    }

    fn check(&self, p: &Path, read: bool) -> Result<PathBuf, CmdError> {
        let resolved = resolve(p)?;
        let FileAccess::Confined { read: r, write: w } = self else { return Ok(resolved) };
        let (root, what) = if read { (r, "read") } else { (w, "write") };
        match root {
            None => Err(CmdError::Access(format!("{what} access is not granted: {}", p.display()))),
            Some(root) if resolved.starts_with(root) => Ok(resolved),
            Some(root) => Err(CmdError::Access(format!("outside the {what} root {}: {}", root.display(), p.display()))),
        }
    }
}

/// Absolute, with links followed; for a file that doesn't exist yet, its folder must exist and
/// the name must be a plain name (no `..`).
fn resolve(p: &Path) -> Result<PathBuf, CmdError> {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        fs::current_dir().map_err(|e| CmdError::Failed(format!("current folder: {e}")))?.join(p)
    };
    if let Ok(c) = fs::canonicalize(&abs) {
        return Ok(c);
    }
    let name = match abs.components().next_back() {
        Some(Component::Normal(n)) => n.to_owned(),
        _ => return Err(CmdError::Params(format!("not a file name: {}", p.display()))),
    };
    let parent = abs.parent().ok_or_else(|| CmdError::Params(format!("no folder: {}", p.display())))?;
    let parent = fs::canonicalize(parent).map_err(|e| CmdError::Failed(format!("{}: {e}", parent.display())))?;
    Ok(parent.join(name))
}

/// The format a path's extension names.
pub fn format_of(p: &Path) -> Result<Format, CmdError> {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    Ok(Format::from_extension(ext)?)
}

/// Read a note. Its size is asked before it is read: a huge file is refused, not loaded.
pub fn open_path(access: &FileAccess, p: &Path) -> Result<(Document, PathBuf), CmdError> {
    let path = access.check_read(p)?;
    let format = format_of(&path)?;
    let len = fs::metadata(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?.len();
    if len > MAX_INPUT_BYTES as u64 {
        return Err(CmdError::Failed(format!("{}: larger than {MAX_INPUT_BYTES} bytes", p.display())));
    }
    let bytes = fs::read(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?;
    let mut doc = pyrite_formats::read(format, &bytes)?;
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if format == Format::Markdown && doc.title.is_empty() {
        doc.title = file_name.strip_suffix(".md").unwrap_or(file_name).to_string();
    }
    Ok((doc, path))
}

/// Write a note, whole, in place of the file ([`atomic_write`]).
pub fn save_path(access: &FileAccess, p: &Path, doc: &Document) -> Result<(Format, PathBuf), CmdError> {
    let path = access.check_write(p)?;
    let format = format_of(&path)?;
    let bytes = pyrite_formats::write(format, doc)?;
    atomic_write(&path, &bytes).map_err(|e| CmdError::Failed(format!("couldn't save {}: {e}", p.display())))?;
    Ok((format, path))
}

/// What a file looked like when Pyrite last read or wrote it: a different stamp means another
/// program changed it since.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    /// When it was written, if the system says.
    pub modified: Option<std::time::SystemTime>,
    /// Its size: two writes in the same instant of a coarse clock often differ by it.
    pub len: u64,
}

/// The file's stamp now (`None`: it doesn't exist or can't be read).
pub fn stamp(access: &FileAccess, p: &Path) -> Option<FileStamp> {
    let path = access.check_read(p).ok()?;
    let meta = fs::metadata(path).ok()?;
    meta.is_file().then(|| file_stamp(&meta))
}

fn file_stamp(meta: &fs::Metadata) -> FileStamp {
    FileStamp { modified: meta.modified().ok(), len: meta.len() }
}

/// `p` relative to the vault `root`, with `/` separators (`None` outside the vault). Both are
/// made canonical first, so links and `..` can't confuse it.
pub fn vault_relative(root: &Path, p: &Path) -> Option<String> {
    let root = fs::canonicalize(root).ok()?;
    let full = match fs::canonicalize(p) {
        Ok(c) => c,
        Err(_) => fs::canonicalize(p.parent()?).ok()?.join(p.file_name()?),
    };
    let rel = full.strip_prefix(&root).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    if parts.is_empty() { None } else { Some(parts.join("/")) }
}

/// Read a UTF-8 text file of at most `max` bytes (themes, snippets).
pub fn read_text(access: &FileAccess, p: &Path, max: usize) -> Result<String, CmdError> {
    let path = access.check_read(p)?;
    let len = fs::metadata(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?.len();
    if len > max as u64 {
        return Err(CmdError::Failed(format!("{}: larger than {max} bytes", p.display())));
    }
    let bytes = fs::read(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?;
    String::from_utf8(bytes).map_err(|_| CmdError::Failed(format!("{}: not UTF-8 text", p.display())))
}

/// The names, without their extension and in order, of the `.{ext}` files directly in a folder
/// (none if it can't be read), at most `max` of them.
pub fn file_stems(access: &FileAccess, dir: &Path, ext: &str, max: usize) -> Vec<String> {
    let Ok(rd) = access
        .check_read(dir)
        .and_then(|d| fs::read_dir(&d).map_err(|e| CmdError::Failed(format!("{}: {e}", dir.display()))))
    else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| fs::is_file(p) && p.extension().is_some_and(|x| x == ext))
        .filter_map(|p| p.file_stem().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names.truncate(max);
    names
}

/// Write a small text file atomically (settings, themes), creating its folders.
pub fn write_text(access: &FileAccess, p: &Path, text: &str) -> Result<PathBuf, CmdError> {
    if let Some(parent) = p.parent() {
        let mut chain: Vec<&Path> = parent.ancestors().take_while(|a| !fs::exists(a)).collect();
        chain.reverse();
        for dir in chain {
            create_folder(access, dir)?;
        }
    }
    let path = access.check_write(p)?;
    atomic_write(&path, text.as_bytes())
        .map_err(|e| CmdError::Failed(format!("couldn't save {}: {e}", p.display())))?;
    Ok(path)
}

/// Read a JSON settings file of at most `max` bytes: `None` when there is none; an error when
/// it can't be read, or isn't a `T`.
pub fn read_json<T: serde::de::DeserializeOwned>(
    access: &FileAccess,
    p: &Path,
    max: usize,
) -> Result<Option<T>, CmdError> {
    if !exists(access, p) {
        return Ok(None);
    }
    let text = read_text(access, p, max)?;
    serde_json::from_str(&text).map(Some).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))
}

/// Write `value` as a JSON settings file, atomically, creating its folders. A file already
/// there that reads but isn't a `T` (the user's typo, a newer version's) is the user's: it is
/// set aside as `NAME.unreadable.json` first, never overwritten. One that can't be read at all
/// (the system denies it, as Android does a vault in the device's storage without the access
/// to all files) is left as it is, and nothing is written. Nothing is written either when
/// `value` can't be put in JSON.
pub fn write_json<T: serde::de::DeserializeOwned>(
    access: &FileAccess,
    p: &Path,
    max: usize,
    value: &impl serde::Serialize,
) -> Result<PathBuf, CmdError> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| CmdError::Failed(format!("couldn't write {}: {e}", p.display())))?;
    if exists(access, p) {
        let path = access.check_read(p)?;
        // Too large to be ours, else its bytes; the system's refusal stops here.
        let there = fs::metadata(&path)
            .and_then(|m| if m.len() > max as u64 { Ok(None) } else { fs::read(&path).map(Some) })
            .map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?;
        let ours = there
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .is_some_and(|there| serde_json::from_str::<T>(&there).is_ok());
        if !ours {
            let aside = unreadable_name(p);
            crate::log::debug(&format!(
                "setting aside {} as {}: not readable as settings",
                p.display(),
                aside.display()
            ));
            rename_file(access, p, &aside)?;
        }
    }
    write_text(access, p, &text)
}

/// Write `value` as a JSON file that only its owner can read (secrets), where the system knows
/// such a thing.
pub fn write_secret(p: &Path, value: &impl serde::Serialize) -> Result<(), CmdError> {
    let failed = |e: &dyn std::fmt::Display| CmdError::Failed(format!("couldn't write {}: {e}", p.display()));
    let text = serde_json::to_string_pretty(value).map_err(|e| failed(&e))?;
    if let Some(parent) = p.parent() {
        ensure_folder(&FileAccess::Unrestricted, parent)?;
    }
    replace(p, |tmp| fs::write_new_secret(tmp, text.as_bytes())).map_err(|e| failed(&e))
}

/// Where [`write_json`] puts a settings file it can't read: `NAME.unreadable.json`, beside it.
pub fn unreadable_name(p: &Path) -> PathBuf {
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    p.with_file_name(format!("{stem}.unreadable{ext}"))
}

/// The first `max` bytes of a file, as text (a cut UTF-8 character at the end is dropped).
pub fn read_head(access: &FileAccess, p: &Path, max: usize) -> Result<String, CmdError> {
    let path = access.check_read(p)?;
    let bytes = fs::read_head(&path, max).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?;
    Ok(match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => {
            let valid = e.utf8_error().valid_up_to();
            let mut bytes = e.into_bytes();
            bytes.truncate(valid);
            String::from_utf8(bytes).unwrap_or_default()
        }
    })
}

/// Write bytes atomically (exports), creating the folders.
pub fn write_bytes(access: &FileAccess, p: &Path, bytes: &[u8]) -> Result<PathBuf, CmdError> {
    if let Some(parent) = p.parent()
        && !parent.as_os_str().is_empty()
    {
        ensure_folder(access, parent)?;
    }
    let dest = access.check_write(p)?;
    atomic_write(&dest, bytes).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?;
    Ok(dest)
}

/// A file's size in bytes.
pub fn file_len(access: &FileAccess, p: &Path) -> Result<u64, CmdError> {
    let path = access.check_read(p)?;
    Ok(fs::metadata(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?.len())
}

/// Read a whole file of at most `max` bytes (images, attachments).
pub fn read_bytes(access: &FileAccess, p: &Path, max: usize) -> Result<Vec<u8>, CmdError> {
    let path = access.check_read(p)?;
    let len = fs::metadata(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?.len();
    if len > max as u64 {
        return Err(CmdError::Failed(format!("{}: larger than {max} bytes", p.display())));
    }
    fs::read(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))
}

/// Copy a file to `to` (which must not exist yet): a temporary sibling, then a rename.
pub fn copy_file(access: &FileAccess, from: &Path, to: &Path) -> Result<PathBuf, CmdError> {
    let src = access.check_read(from)?;
    let dest = access.check_write(to)?;
    if fs::exists(&dest) {
        return Err(CmdError::Failed(format!("{} already exists", to.display())));
    }
    if !fs::is_file(&src) {
        return Err(CmdError::Params(format!("{} is not a file", from.display())));
    }
    let bytes = fs::read(&src).map_err(|e| CmdError::Failed(format!("{}: {e}", from.display())))?;
    atomic_write(&dest, &bytes).map_err(|e| CmdError::Failed(format!("{}: {e}", to.display())))?;
    Ok(dest)
}

/// When a file was made, in seconds since 1970 (UTC): its creation time where the file system
/// keeps one, else its last change, whichever is earlier.
pub fn file_birth(access: &FileAccess, p: &Path) -> Option<i64> {
    let path = access.check_read(p).ok()?;
    let meta = fs::metadata(path).ok()?;
    let secs = |t: std::io::Result<std::time::SystemTime>| {
        t.ok()?.duration_since(std::time::UNIX_EPOCH).ok().and_then(|d| i64::try_from(d.as_secs()).ok())
    };
    match (secs(meta.created()), secs(meta.modified())) {
        (Some(c), Some(m)) => Some(c.min(m)),
        (c, m) => c.or(m),
    }
}

/// Whether `p` exists and may be read.
pub fn exists(access: &FileAccess, p: &Path) -> bool {
    access.check_read(p).is_ok_and(|c| fs::exists(&c))
}

/// Whether a file is there, or why that can't be known (the system refuses to look, as Android
/// does in the device's storage without the access to all files), where [`exists`] says no.
pub fn is_there(access: &FileAccess, p: &Path) -> Result<bool, CmdError> {
    match fs::metadata(p) {
        Ok(_) => access.check_read(p).map(|_| true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(CmdError::Failed(format!("{}: {e}", p.display()))),
    }
}

/// `dir/stem.ext`, or `dir/stem 1.ext`, `dir/stem 2.ext`… the first that doesn't exist.
pub fn free_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let dotted = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    let first = dir.join(format!("{stem}{dotted}"));
    if !fs::exists(&first) {
        return first;
    }
    let numbered = (1..MAX_NUMBERED).map(|n| dir.join(format!("{stem} {n}{dotted}")));
    // Past them, a number from the clock: the name found is written to, so it must be free (a
    // taken one was given back here, and its file written over).
    let now = crate::clock::system_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let stamped = (0..1000u32).map(|k| dir.join(format!("{stem} {now}-{k}{dotted}")));
    numbered.chain(stamped).find(|p| !fs::exists(p)).unwrap_or(first)
}

/// The numbers [`free_name`] tries after the name itself (`stem 1` … `stem 9999`).
const MAX_NUMBERED: u32 = 10_000;

/// Create an empty file; never overwrites one.
pub fn create_file(access: &FileAccess, p: &Path) -> Result<PathBuf, CmdError> {
    if fs::exists(p) {
        return Err(CmdError::Failed(format!("{} already exists", p.display())));
    }
    write_text(access, p, "")
}

/// The folders in `dir` (hidden ones skipped), sorted by name: `(name, path)`.
pub fn list_folders(access: &FileAccess, dir: &Path) -> Result<Vec<(String, PathBuf)>, CmdError> {
    let dir = access.check_read(dir)?;
    let entries = fs::read_dir(&dir).map_err(|e| CmdError::Failed(format!("{}: {e}", dir.display())))?;
    let mut out: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| !n.starts_with('.'))
        .take(10_000)
        .collect();
    out.sort_by_key(|(n, _)| n.to_lowercase());
    Ok(out)
}

/// Whether `p` is a folder.
pub fn is_folder(access: &FileAccess, p: &Path) -> bool {
    access.check_read(p).is_ok_and(|c| fs::is_dir(&c))
}

/// The files in `dir` (hidden ones skipped), sorted by name: `(name, size in bytes)`. At most
/// `max` of them.
pub fn list_files(access: &FileAccess, dir: &Path, max: usize) -> Result<Vec<(String, u64)>, CmdError> {
    let dir = access.check_read(dir)?;
    let entries = fs::read_dir(&dir).map_err(|e| CmdError::Failed(format!("{}: {e}", dir.display())))?;
    let mut out: Vec<(String, u64)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(fs::Metadata::is_file)?;
            Some((e.file_name().to_string_lossy().into_owned(), meta.len()))
        })
        .filter(|(n, _)| !n.starts_with('.'))
        .take(max)
        .collect();
    out.sort();
    Ok(out)
}

/// Whether a folder looks like a vault (it has Pyrite's or Obsidian's settings folder).
pub fn is_vault(dir: &Path) -> bool {
    fs::is_dir(&dir.join(".pyrite")) || fs::is_dir(&dir.join(".obsidian"))
}

/// The vault a folder belongs to: the folder itself or the nearest of its parents that is a
/// vault ([`is_vault`]); `None` when none is.
pub fn enclosing_vault(access: &FileAccess, dir: &Path) -> Result<Option<PathBuf>, CmdError> {
    let resolved = access.check_read(dir)?;
    Ok(resolved.ancestors().find(|a| is_vault(a)).map(Path::to_path_buf))
}

/// Create a folder (and its parents) if it doesn't exist yet.
pub fn ensure_folder(access: &FileAccess, dir: &Path) -> Result<(), CmdError> {
    if fs::is_dir(dir) {
        return Ok(());
    }
    let mut chain: Vec<&Path> = dir.ancestors().take_while(|a| !fs::exists(a)).collect();
    chain.reverse();
    for d in chain {
        create_folder(access, d)?;
    }
    Ok(())
}

/// Make Pyrite's own folder `dir` (its cache, its profile) if it isn't there, readable by its
/// user only: it holds copies of notes (snapshots, pictures) and keys, and a home folder may be
/// open to the computer's other users. A folder already there keeps its rights.
pub fn private_folder(dir: &Path) {
    if !fs::exists(dir) {
        let _ = fs::create_private_dir(dir);
    }
}

/// The user's home folder (where a folder picker starts).
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

/// The app's own folder, when the system gives one rather than a home (Android). Set once, at
/// start ([`set_app_dir`]).
static APP_DIR: OnceLock<PathBuf> = OnceLock::new();

/// The app's own folder, given by the system (Android's internal data folder): where Pyrite
/// keeps what [`cache_dir`] holds elsewhere. Only the first call counts: `false` when one was
/// already set, or for a relative path.
pub fn set_app_dir(dir: PathBuf) -> bool {
    dir.is_absolute() && APP_DIR.set(dir).is_ok()
}

/// The user's cache folder for Pyrite (the recent vaults): `PYRITE_CACHE_DIR`, else the app's
/// own folder when the system gave one ([`set_app_dir`]), else `%LOCALAPPDATA%\Pyrite` on
/// Windows, `~/Library/Caches/Pyrite` on macOS, `$XDG_CACHE_HOME/pyrite` or `~/.cache/pyrite`
/// elsewhere. `None` without a home (wasm).
pub fn cache_dir() -> Option<PathBuf> {
    cache_dir_in(APP_DIR.get())
}

fn cache_dir_in(app_dir: Option<&PathBuf>) -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("PYRITE_CACHE_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    if let Some(d) = app_dir {
        return Some(d.clone());
    }
    if cfg!(target_os = "windows") {
        return std::env::var_os("LOCALAPPDATA").map(|a| PathBuf::from(a).join("Pyrite"));
    }
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join("Library/Caches/Pyrite"));
    }
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
        .or_else(|| home.map(|h| h.join(".cache")))
        .map(|c| c.join("pyrite"))
}

/// The user's settings folder for Pyrite: `PYRITE_PROFILE_DIR`, else the app's own folder when
/// the system gave one ([`set_app_dir`]), else the platform's. `None` without a home (wasm).
pub fn profile_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("PYRITE_PROFILE_DIR") {
        return Some(PathBuf::from(d));
    }
    if let Some(d) = APP_DIR.get() {
        return Some(d.clone());
    }
    if cfg!(target_os = "windows") {
        return std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Pyrite"));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join("Library/Application Support/Pyrite"));
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".config")))
        .map(|c| c.join("pyrite"))
}

/// Delete a file safely, checking permissions first.
pub fn delete_file(access: &FileAccess, p: &Path) -> Result<(), CmdError> {
    let path = access.check_write(p)?;
    fs::remove_file(&path).map_err(|e| CmdError::Failed(format!("couldn't delete {}: {e}", p.display())))
}

/// Delete a file, or a folder and what it holds, for good.
pub fn delete_path(access: &FileAccess, p: &Path) -> Result<(), CmdError> {
    let path = access.check_write(p)?;
    let meta = fs::symlink_metadata(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?;
    if meta.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) }
        .map_err(|e| CmdError::Failed(format!("couldn't delete {}: {e}", p.display())))
}

/// Create a directory inside the vault.
pub fn create_folder(access: &FileAccess, p: &Path) -> Result<PathBuf, CmdError> {
    let path = access.check_write(p)?;
    fs::create_dir_all(&path).map_err(|e| CmdError::Failed(format!("couldn't create folder {}: {e}", p.display())))?;
    Ok(path)
}

/// Rename / move a file within the permitted areas.
pub fn rename_file(access: &FileAccess, from: &Path, to: &Path) -> Result<PathBuf, CmdError> {
    let from_canon = access.check_write(from)?;
    let to_path = access.check_write(to)?;
    fs::rename(&from_canon, &to_path)
        .map_err(|e| CmdError::Failed(format!("couldn't rename {} to {}: {e}", from.display(), to.display())))?;
    Ok(to_path)
}

/// Move a file or a folder, to another disk too (a rename where it can, else a copy, then the
/// original removed once the copy is whole).
pub fn move_path(access: &FileAccess, from: &Path, to: &Path) -> Result<PathBuf, CmdError> {
    let from_canon = access.check_write(from)?;
    let to_path = access.check_write(to)?;
    match fs::rename(&from_canon, &to_path) {
        Ok(()) => return Ok(to_path),
        Err(e) if e.kind() != std::io::ErrorKind::CrossesDevices => {
            return Err(CmdError::Failed(format!("couldn't move {} to {}: {e}", from.display(), to.display())));
        }
        Err(_) => {}
    }
    let failed =
        |e: std::io::Error| CmdError::Failed(format!("couldn't move {} to {}: {e}", from.display(), to.display()));
    copy_tree(&from_canon, &to_path, 0).map_err(failed)?;
    if fs::is_dir(&from_canon) { fs::remove_dir_all(&from_canon) } else { fs::remove_file(&from_canon) }
        .map_err(failed)?;
    Ok(to_path)
}

/// Copy a file, or a folder and what it holds (links are not followed).
fn copy_tree(from: &Path, to: &Path, depth: usize) -> std::io::Result<()> {
    if depth > MAX_FOLDER_DEPTH {
        return Err(std::io::Error::other(format!("folders nested deeper than {MAX_FOLDER_DEPTH}")));
    }
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()), depth + 1)?;
        }
        Ok(())
    } else if meta.file_type().is_symlink() {
        Err(std::io::Error::other(format!("{}: a link", from.display())))
    } else {
        fs::copy(from, to).map(|_| ())
    }
}

/// Scan a directory and return a hierarchical [`VaultItem`] tree.
pub fn scan_vault(access: &FileAccess, root: &Path) -> Result<VaultItem, CmdError> {
    scan_vault_sorted(access, root, FileSort::NameAsc)
}

/// [`scan_vault`], each folder in `order`.
pub fn scan_vault_sorted(access: &FileAccess, root: &Path, order: FileSort) -> Result<VaultItem, CmdError> {
    let canon_root = access.check_read(root)?;
    Ok(scan_dir_rec(&canon_root, &canon_root, 0, order)?.0)
}

/// [`scan_vault`], and the [`stamp`] of each file, read on the way: the folders' listing has
/// them already (one look at the disk per file, not two).
pub fn scan_vault_stamped(
    access: &FileAccess,
    root: &Path,
) -> Result<(VaultItem, HashMap<VaultPath, FileStamp>), CmdError> {
    let canon_root = access.check_read(root)?;
    let (tree, stamps) = scan_dir_rec(&canon_root, &canon_root, 0, FileSort::NameAsc)?;
    Ok((tree, stamps.into_iter().collect()))
}

/// The date of the file at `p` that `order` sorts by, if it can be read.
pub fn sort_time(access: &FileAccess, p: &Path, order: FileSort) -> Option<SystemTime> {
    let path = access.check_read(p).ok()?;
    meta_sort_time(&fs::metadata(path).ok()?, order)
}

/// The date of a file that `order` sorts by (a file system without creation dates gives the
/// last change).
fn meta_sort_time(meta: &fs::Metadata, order: FileSort) -> Option<SystemTime> {
    match order {
        FileSort::NameAsc | FileSort::NameDesc => None,
        FileSort::ModifiedNew | FileSort::ModifiedOld => meta.modified().ok(),
        FileSort::CreatedNew | FileSort::CreatedOld => meta.created().or_else(|_| meta.modified()).ok(),
    }
}

/// A name split into its stem and its extension (`Alpha.md`: `Alpha` and `md`). A folder, or a
/// name with no dot to split at, has none: its whole name is its stem.
fn stem_and_extension(name: &str, file: bool) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if file && !stem.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

/// The explorer's order of two names, shared with search: the stem as a reader expects (case and
/// accents aside, a run of digits by its number, so `Alpha` < `Alpha 1` < `Alpha 2` < `Alpha 10`),
/// then the extension, then the name itself. `file` is false for a folder's name.
pub(crate) fn name_order(a: &str, b: &str, file: bool) -> std::cmp::Ordering {
    use crate::fuzzy::sort_key;
    let ((stem_a, ext_a), (stem_b, ext_b)) = (stem_and_extension(a, file), stem_and_extension(b, file));
    crate::bases::value::natural(&sort_key(stem_a), &sort_key(stem_b))
        .then_with(|| sort_key(ext_a).cmp(&sort_key(ext_b)))
        .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
        .then_with(|| a.cmp(b))
}

/// A folder's items in `order`: its folders first, in name order (reversed by Z to A), then
/// its notes. Names sort as a reader expects ([`name_order`]): `apple` before `Zebra`, `Été`
/// among the E's, `Alpha 2` before `Alpha 10`, `Alpha.md` before `Alpha 1.md`.
fn sorted_items(
    mut folders: Vec<VaultItem>,
    mut notes: Vec<(VaultItem, Option<SystemTime>)>,
    order: FileSort,
) -> Vec<VaultItem> {
    folders.sort_by(|a, b| name_order(a.name(), b.name(), false));
    notes.sort_by(|(a, _), (b, _)| name_order(a.name(), b.name(), true));
    match order {
        FileSort::NameAsc => {}
        FileSort::NameDesc => {
            folders.reverse();
            notes.reverse();
        }
        // (Stable: notes of the same date stay in name order.)
        FileSort::ModifiedNew | FileSort::CreatedNew => notes.sort_by_key(|(_, t)| std::cmp::Reverse(*t)),
        FileSort::ModifiedOld | FileSort::CreatedOld => notes.sort_by_key(|(_, t)| *t),
    }
    folders.extend(notes.into_iter().map(|(n, _)| n));
    folders
}

/// A folder's tree, and the stamp of each file in it. The vault's own folders are listed on
/// every core (each a share of the vault), those under them on the thread listing them.
fn scan_dir_rec(
    base: &Path,
    current: &Path,
    depth: usize,
    order: FileSort,
) -> Result<(VaultItem, Vec<(VaultPath, FileStamp)>), CmdError> {
    if depth > MAX_FOLDER_DEPTH {
        return Err(CmdError::Failed(format!("vault folder nesting exceeds max depth of {MAX_FOLDER_DEPTH}")));
    }

    let rel_str = current.strip_prefix(base).unwrap_or(current).to_string_lossy().replace('\\', "/");
    let name = current.file_name().and_then(|n| n.to_str()).unwrap_or("vault").to_string();
    let folder_path = if rel_str.is_empty() {
        VaultPath::new("vault").unwrap_or_default()
    } else {
        VaultPath::new(&rel_str).unwrap_or_default()
    };

    let entries = fs::read_dir(current).map_err(|e| CmdError::Failed(format!("{}: {e}", current.display())))?;
    let mut subfolders = Vec::new();
    let mut notes = Vec::new();
    let mut stamps = Vec::new();

    // An entry that can't be read is left out, as a folder that can't be (below): the rest of
    // the vault opens.
    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().to_string();

        // Skip hidden files/directories (e.g. .git, .obsidian, .pyrite)
        if file_name.starts_with('.') {
            continue;
        }

        let Ok(file_type) = entry.file_type() else { continue };

        if file_type.is_dir() {
            subfolders.push(path);
        } else if file_type.is_file() {
            let entry_rel = path.strip_prefix(base).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            let meta = entry.metadata().ok();
            let size = meta.as_ref().map_or(0, |m| m.len() as usize);
            let time = meta.as_ref().and_then(|m| meta_sort_time(m, order));
            if let Ok(vp) = VaultPath::new(&entry_rel) {
                if let Some(m) = &meta {
                    stamps.push((vp.clone(), file_stamp(m)));
                }
                notes.push((VaultItem::Note { path: vp, name: file_name, size_bytes: size }, time));
            }
        }
    }
    let scan = |p: &PathBuf| scan_dir_rec(base, p, depth + 1, order);
    let below = if depth == 0 {
        crate::parallel::map_from(&subfolders, 2, &scan)
    } else {
        subfolders.iter().map(scan).collect()
    };
    let mut folders = Vec::with_capacity(below.len());
    for scanned in below {
        match scanned {
            Ok((folder, inside)) => {
                folders.push(folder);
                stamps.extend(inside);
            }
            // `lost+found` at a drive's root, another user's folder, one nested too deep.
            Err(e) => crate::log::debug(&format!("vault scan: left out: {e}")),
        }
    }

    Ok((VaultItem::Folder { path: folder_path, name, children: sorted_items(folders, notes, order) }, stamps))
}

/// Write to an exclusively created sibling, sync it, then rename over the destination.
/// The original stays intact until the new content is safely on disk.
pub fn atomic_write(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    replace(dest, |tmp| fs::write_new(tmp, bytes))
}

fn replace(dest: &Path, write: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp = dest.with_file_name(format!(".pyrite-save-{}-{id}.tmp", fs::process_id()));
    let result = (|| {
        write(&tmp)?;
        fs::keep_permissions(dest, &tmp)?;
        fs::rename(&tmp, dest)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {

    /// The explorer's order of the stems: the number in a name counts as a number, the
    /// extension comes after the stem (a tie), so `Alpha` < `Alpha 1` < `Alpha 2` < `Alpha 10`
    /// and `Alpha.canvas` before `Alpha.md`.
    #[test]
    fn names_sort_by_their_stem_then_their_extension() {
        let note =
            |n: &str| (VaultItem::Note { path: VaultPath::new(n).unwrap(), name: n.to_string(), size_bytes: 0 }, None);
        let notes = ["Alpha 10.md", "Alpha.md", "Alpha 2.md", "Alpha 1.md", "Alpha.canvas"].map(note).to_vec();
        let items = sorted_items(vec![], notes, FileSort::NameAsc);
        let names: Vec<&str> = items.iter().map(VaultItem::name).collect();
        assert_eq!(names, ["Alpha.canvas", "Alpha.md", "Alpha 1.md", "Alpha 2.md", "Alpha 10.md"]);
        let folders = ["v1.2", "v1"].map(|n| VaultItem::Folder {
            path: VaultPath::new(n).unwrap(),
            name: n.to_string(),
            children: vec![],
        });
        let items = sorted_items(folders.to_vec(), vec![], FileSort::NameAsc);
        let names: Vec<&str> = items.iter().map(VaultItem::name).collect();
        assert_eq!(names, ["v1", "v1.2"], "a folder's dot is part of its name");
    }

    /// A reader's order: case and accents aside (« Été » among the E's, not after « Zebra »),
    /// ties by the name itself, folders first.
    #[test]
    fn names_sort_as_a_reader_expects() {
        let note = |n: &str| {
            (
                VaultItem::Note {
                    path: VaultPath::new(&format!("{n}.md")).unwrap(),
                    name: n.to_string(),
                    size_bytes: 0,
                },
                None,
            )
        };
        let folder =
            |n: &str| VaultItem::Folder { path: VaultPath::new(n).unwrap(), name: n.to_string(), children: vec![] };
        let notes = ["Rien", "Été", "apple", "Zebra", "ete", "Eagle", "Ölfass", "Ozone"].map(note).to_vec();
        let items = sorted_items(vec![folder("Zoo"), folder("Écoles")], notes, FileSort::NameAsc);
        let names: Vec<&str> = items.iter().map(VaultItem::name).collect();
        assert_eq!(names, ["Écoles", "Zoo", "apple", "Eagle", "ete", "Été", "Ölfass", "Ozone", "Rien", "Zebra"]);
    }
    use super::*;

    /// Android gives no home: the folder the system gives the app holds what the cache folder
    /// holds elsewhere (`PYRITE_CACHE_DIR` still comes first); a relative one is refused.
    #[test]
    fn the_app_folder_given_by_the_system_is_the_cache_folder() {
        let app = PathBuf::from("/data/user/0/fr.garamond.pyrite/files");
        let asked = std::env::var_os("PYRITE_CACHE_DIR").filter(|d| !d.is_empty()).map(PathBuf::from);
        assert_eq!(cache_dir_in(Some(&app)), asked.or(Some(app)));
        assert!(!set_app_dir(PathBuf::from("relative/folder")));
    }

    /// A folder that can't be read (`lost+found` at a drive's root, another user's) is left
    /// out: the rest of the vault opens.
    #[cfg(unix)]
    #[test]
    fn an_unreadable_folder_leaves_the_vault_readable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("unreadable");
        std::fs::write(dir.join("A.md"), "a").unwrap();
        std::fs::create_dir_all(dir.join("ok")).unwrap();
        std::fs::write(dir.join("ok/B.md"), "b").unwrap();
        let locked = dir.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::write(locked.join("C.md"), "c").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read_dir(&locked).is_ok() {
            // Run as root (FreeBSD's CI machine): nothing is refused.
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let scanned = scan_vault(&FileAccess::Unrestricted, &dir);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        let notes: Vec<String> = scanned.unwrap().notes().map(|p| p.as_str().to_string()).collect();
        assert_eq!(notes, ["ok/B.md", "A.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Saving a note through a new file keeps its rights: one readable by its owner only stays
    /// so (it became readable by all, the system's default for a new file).
    #[cfg(unix)]
    #[test]
    fn a_saved_file_keeps_its_rights() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("rights");
        let p = dir.join("Private.md");
        std::fs::write(&p, "a").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
        atomic_write(&p, b"b").unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "b");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Pyrite's own folders are made readable by their user only; one already there keeps its
    /// rights.
    #[cfg(unix)]
    #[test]
    fn pyrites_folders_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("private");
        let made = dir.join("cache/pyrite");
        private_folder(&made);
        assert_eq!(std::fs::metadata(&made).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::set_permissions(&made, std::fs::Permissions::from_mode(0o755)).unwrap();
        private_folder(&made);
        assert_eq!(std::fs::metadata(&made).unwrap().permissions().mode() & 0o777, 0o755);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every numbered name taken, the name found is still a free one: it is written to.
    #[test]
    fn a_free_name_is_never_one_taken() {
        let dir = temp_dir("free-name");
        std::fs::write(dir.join("N.md"), "keep").unwrap();
        for n in 1..MAX_NUMBERED {
            std::fs::write(dir.join(format!("N {n}.md")), "keep").unwrap();
        }
        let p = free_name(&dir, "N", "md");
        assert!(!p.exists(), "{}", p.display());
        assert_eq!(p.parent(), Some(dir.as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pyrite-io-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct Prefs {
        size: u32,
    }

    #[test]
    fn a_settings_file_reads_back_what_was_written() {
        let d = temp_dir("json-round");
        let any = FileAccess::Unrestricted;
        let f = d.join("deep/prefs.json");
        assert_eq!(read_json::<Prefs>(&any, &f, 1024).unwrap(), None);
        write_json::<Prefs>(&any, &f, 1024, &Prefs { size: 3 }).unwrap();
        assert_eq!(read_json::<Prefs>(&any, &f, 1024).unwrap(), Some(Prefs { size: 3 }));
        assert!(!d.join("deep/prefs.unreadable.json").exists());
    }

    #[test]
    fn a_settings_file_that_cant_be_read_is_set_aside_never_overwritten() {
        let d = temp_dir("json-aside");
        let any = FileAccess::Unrestricted;
        let f = d.join("prefs.json");
        // A typo, a field of the wrong type, a file too large: each is the user's, kept whole.
        for (i, mine) in ["{\"size\": 3,}", "{\"size\": \"big\"}", "{\"size\": 30000000000}"].iter().enumerate() {
            fs::write(&f, mine).unwrap();
            assert!(read_json::<Prefs>(&any, &f, 1024).is_err(), "{mine}");
            write_json::<Prefs>(&any, &f, 1024, &Prefs { size: i as u32 }).unwrap();
            assert_eq!(std::fs::read_to_string(d.join("prefs.unreadable.json")).unwrap(), *mine);
            assert_eq!(read_json::<Prefs>(&any, &f, 1024).unwrap(), Some(Prefs { size: i as u32 }));
        }
        let big = format!("{{\"size\": 1{}}}", " ".repeat(2000));
        fs::write(&f, &big).unwrap();
        assert!(read_json::<Prefs>(&any, &f, 1024).is_err());
        write_json::<Prefs>(&any, &f, 1024, &Prefs { size: 9 }).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("prefs.unreadable.json")).unwrap(), big);
    }

    #[test]
    fn what_cant_be_written_as_json_leaves_the_file_alone() {
        let d = temp_dir("json-fail");
        let any = FileAccess::Unrestricted;
        let f = d.join("map.json");
        fs::write(&f, "{\"kept\": 1}").unwrap();
        // JSON's keys are strings: a map keyed by numbers pairs can't be written.
        let bad: std::collections::BTreeMap<(u8, u8), u8> = [((1, 2), 3)].into();
        assert!(write_json::<serde_json::Value>(&any, &f, 1024, &bad).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "{\"kept\": 1}");
    }

    #[test]
    fn confinement_refuses_paths_outside_the_roots() {
        let root = temp_dir("confine");
        let inside = root.join("in.txt");
        fs::write(&inside, "x").unwrap();
        let access = FileAccess::confined(Some(&root), None).unwrap();
        assert!(access.check_read(&inside).is_ok());
        assert!(access.check_read(&root.join("../x.txt")).is_err());
        assert!(matches!(access.check_write(&root.join("out.txt")), Err(CmdError::Access(_))));
        assert!(matches!(FileAccess::deny_all().check_read(&inside), Err(CmdError::Access(_))));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn save_then_open_round_trips_and_leaves_no_temporary_file() {
        let root = temp_dir("save");
        let doc = Document::from_text("Hello\nWorld").unwrap();
        let file = root.join("a.pyrite");
        save_path(&FileAccess::Unrestricted, &file, &doc).unwrap();
        let (back, _) = open_path(&FileAccess::Unrestricted, &file).unwrap();
        assert_eq!(back, doc);
        let names: Vec<_> = fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names.len(), 1, "{names:?}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn markdown_save_and_open() {
        let root = temp_dir("md-save");
        let doc = Document::from_text("# My Note\nParagraph text").unwrap();
        let file = root.join("note.md");
        save_path(&FileAccess::Unrestricted, &file, &doc).unwrap();
        let (back, _) = open_path(&FileAccess::Unrestricted, &file).unwrap();
        assert_eq!(back.title, "note");
        assert_eq!(back.blocks.len(), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn vault_scanning_and_file_ops() {
        let root = temp_dir("scan");
        let sub = root.join("subfolder");
        fs::create_dir_all(&sub).unwrap();
        fs::write(root.join("root-note.md"), "# Root").unwrap();
        fs::write(sub.join("nested-note.md"), "# Nested").unwrap();
        fs::write(root.join(".hidden.md"), "secret").unwrap();

        let access = FileAccess::Unrestricted;
        let tree = scan_vault(&access, &root).unwrap();
        if let VaultItem::Folder { children, .. } = tree {
            assert_eq!(children.len(), 2); // subfolder and root-note.md, .hidden.md ignored
            assert_eq!(children[0].name(), "subfolder");
            assert_eq!(children[1].name(), "root-note.md");
        } else {
            panic!("expected folder");
        }

        // Rename test
        let from = root.join("root-note.md");
        let to = root.join("renamed-note.md");
        rename_file(&access, &from, &to).unwrap();
        assert!(!from.exists());
        assert!(to.exists());

        // Delete test
        delete_file(&access, &to).unwrap();
        assert!(!to.exists());

        let _ = fs::remove_dir_all(&root);
    }
}

/// A font of the system's, for a script Pyrite's bundled fonts don't draw: its file's name,
/// its bytes, and the face to use in a collection (`.ttc`).
#[derive(Clone, Debug)]
pub struct SystemFont {
    /// Its file's name.
    pub name: String,
    /// The file.
    pub bytes: Vec<u8>,
    /// The face, in a collection.
    pub index: u32,
}

/// Biggest font file read (a CJK collection is 20–60 MB).
const MAX_FONT_BYTES: usize = 96 * 1024 * 1024;
/// Most directory entries looked at while searching the font folders.
const MAX_FONT_ENTRIES: usize = 50_000;

/// The folders where the system keeps fonts, then `PYRITE_FONT_DIRS` (a path list).
fn font_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> =
        std::env::var_os("PYRITE_FONT_DIRS").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default();
    let home = home();
    if cfg!(target_os = "windows") {
        if let Some(w) = std::env::var_os("WINDIR") {
            dirs.push(PathBuf::from(w).join("Fonts"));
        }
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(l).join("Microsoft/Windows/Fonts"));
        }
    } else if cfg!(target_os = "macos") {
        dirs.extend(["/System/Library/Fonts", "/Library/Fonts"].map(PathBuf::from));
        if let Some(h) = &home {
            dirs.push(h.join("Library/Fonts"));
        }
    } else {
        dirs.extend(
            ["/usr/share/fonts", "/usr/local/share/fonts", "/run/current-system/sw/share/X11/fonts"].map(PathBuf::from),
        );
        if let Some(d) = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
            dirs.push(PathBuf::from(d).join("fonts"));
        }
        if let Some(h) = &home {
            dirs.extend([h.join(".local/share/fonts"), h.join(".fonts"), h.join(".nix-profile/share/fonts")]);
        }
    }
    dirs
}

/// Where Hunspell dictionaries are: `downloaded` (those the user got through Pyrite),
/// `PYRITE_DICT_DIRS` (a path list), then the system's usual folders.
pub fn dictionary_dirs(downloaded: Option<PathBuf>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = downloaded.into_iter().collect();
    dirs.extend(
        std::env::var_os("PYRITE_DICT_DIRS").map(|v| std::env::split_paths(&v).collect::<Vec<_>>()).unwrap_or_default(),
    );
    let home = home();
    if cfg!(target_os = "macos") {
        dirs.extend(home.iter().map(|h| h.join("Library/Spelling")));
        dirs.push(PathBuf::from("/Library/Spelling"));
    } else if !cfg!(target_os = "windows") {
        dirs.extend(
            [
                "/usr/share/hunspell",
                "/usr/share/myspell",
                "/usr/local/share/hunspell",
                "/run/current-system/sw/share/hunspell",
            ]
            .map(PathBuf::from),
        );
        dirs.extend(home.iter().map(|h| h.join(".nix-profile/share/hunspell")));
    }
    dirs
}

/// Every `.aff` file of `dirs` with its `.dic` beside it (not their subfolders).
pub(crate) fn dictionary_files(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(rd) = fs::read_dir(dir) else { continue };
        let mut here: Vec<PathBuf> = rd
            .flatten()
            .take(MAX_FONT_ENTRIES)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "aff") && fs::is_file(&p.with_extension("dic")))
            .collect();
        here.sort();
        out.extend(here);
    }
    out
}

/// A font file's bytes.
pub fn read_font(path: &Path) -> Option<Vec<u8>> {
    read_bytes(&FileAccess::Unrestricted, path, MAX_FONT_BYTES).ok()
}

/// Every font file under the font folders, by lower-case file name (the first found wins).
pub(crate) fn font_files() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut seen = 0usize;
    let mut stack: Vec<(PathBuf, u32)> = font_dirs().into_iter().map(|d| (d, 0)).collect();
    stack.reverse();
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            seen = seen.saturating_add(1);
            if seen > MAX_FONT_ENTRIES {
                return out;
            }
            let p = e.path();
            if fs::is_dir(&p) {
                if depth < 6 {
                    stack.push((p, depth + 1));
                }
                continue;
            }
            let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            if [".ttf", ".otf", ".ttc"].iter().any(|x| name.ends_with(x)) {
                out.push((name, p));
            }
        }
    }
    out
}

/// The system's font for a language Pyrite's bundled fonts don't draw (Chinese, Japanese,
/// Korean, Armenian, Georgian), if one is installed: the first of the language's usual fonts
/// found (Noto, Source Han, the Windows and macOS defaults, DejaVu for Armenian and Georgian).
/// `None` on the web and when none is there (the text then shows as boxes).
pub fn script_font(lang: pyrite_i18n::Lang) -> Option<SystemFont> {
    use pyrite_i18n::Lang;
    if cfg!(target_arch = "wasm32") || lang.bundled_fonts() {
        return None;
    }
    // (a file name's start, the face in Noto's CJK collection: JP 0, KR 1, SC 2, TC 3).
    let noto = match lang {
        Lang::Ja => 0,
        Lang::Ko => 1,
        Lang::ZhHant => 3,
        _ => 2,
    };
    let wanted: &[(&str, u32)] = match lang {
        Lang::Ja => &[
            ("notosanscjkjp-regular", 0),
            ("notosansjp-regular", 0),
            ("sourcehansansjp-regular", 0),
            ("yugothr.ttc", 0),
            ("meiryo.ttc", 0),
            ("msgothic.ttc", 0),
            ("ヒラギノ角ゴシック w3", 0),
            ("hiraginosans-w3", 0),
        ],
        Lang::Ko => &[
            ("notosanscjkkr-regular", 0),
            ("notosanskr-regular", 0),
            ("sourcehansanskr-regular", 0),
            ("malgun.ttf", 0),
            ("applesdgothicneo.ttc", 0),
            ("nanumgothic.ttf", 0),
        ],
        Lang::ZhHant => &[
            ("notosanscjktc-regular", 0),
            ("notosanstc-regular", 0),
            ("sourcehansanstc-regular", 0),
            ("msjh.ttc", 0),
            ("pingfang.ttc", 0),
        ],
        Lang::ZhHans => &[
            ("notosanscjksc-regular", 0),
            ("notosanssc-regular", 0),
            ("sourcehansanssc-regular", 0),
            ("msyh.ttc", 0),
            ("pingfang.ttc", 0),
            ("hiragino sans gb", 0),
            ("wqy-microhei", 0),
            ("wqy-zenhei", 0),
            ("droidsansfallbackfull", 0),
        ],
        Lang::Hy => &[("notosansarmenian-regular", 0), ("sylfaen.ttf", 0), ("mshtakan", 0), ("dejavusans.ttf", 0)],
        Lang::Ka => &[("notosansgeorgian-regular", 0), ("sylfaen.ttf", 0), ("dejavusans.ttf", 0)],
        _ => &[],
    };
    let cjk = matches!(lang, Lang::Ja | Lang::Ko | Lang::ZhHans | Lang::ZhHant);
    let files = font_files();
    let pick = wanted
        .iter()
        .find_map(|(start, i)| files.iter().find(|(n, _)| n.starts_with(start)).map(|(n, p)| (n, p, *i)))
        // Noto's collection of every CJK language: the language's face.
        .or_else(|| {
            cjk.then(|| files.iter().find(|(n, _)| n.starts_with("notosanscjk-regular")).map(|(n, p)| (n, p, noto)))
                .flatten()
        })?;
    let bytes = read_bytes(&FileAccess::Unrestricted, pick.1, MAX_FONT_BYTES).ok()?;
    Some(SystemFont { name: pick.0.clone(), bytes, index: pick.2 })
}
