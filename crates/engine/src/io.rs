//! File I/O dispatch: the only place in the engine that touches the file system (a test keeps
//! command modules from doing it on their own). Paths are checked against the session's
//! [`FileAccess`]; saves are atomic (temporary sibling, sync, rename): a failed save never
//! damages the previous file.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use pyrite_formats::{Format, MAX_INPUT_BYTES};
use pyrite_model::Document;

use crate::CmdError;

/// What files commands may read and write.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum FileAccess {
    /// The desktop app and the CLI: the user's own rights.
    #[default]
    Unrestricted,
    /// Agents: only below these roots (canonical); `None` grants nothing.
    Confined { read: Option<PathBuf>, write: Option<PathBuf> },
}

impl FileAccess {
    pub fn deny_all() -> Self {
        FileAccess::Confined { read: None, write: None }
    }

    /// Confine to existing folders (made canonical, so links can't lead out).
    pub fn confined(read: Option<&Path>, write: Option<&Path>) -> Result<Self, String> {
        let canon = |p: &Path| -> Result<PathBuf, String> {
            let c = fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()))?;
            if c.is_dir() { Ok(c) } else { Err(format!("{}: not a folder", p.display())) }
        };
        Ok(FileAccess::Confined { read: read.map(canon).transpose()?, write: write.map(canon).transpose()? })
    }

    pub fn check_read(&self, p: &Path) -> Result<PathBuf, CmdError> {
        self.check(p, true)
    }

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
        std::env::current_dir().map_err(|e| CmdError::Failed(format!("current folder: {e}")))?.join(p)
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

pub fn open_path(access: &FileAccess, p: &Path) -> Result<(Document, PathBuf), CmdError> {
    let path = access.check_read(p)?;
    let format = format_of(&path)?;
    let len = fs::metadata(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?.len();
    if len > MAX_INPUT_BYTES as u64 {
        return Err(CmdError::Failed(format!("{}: larger than {MAX_INPUT_BYTES} bytes", p.display())));
    }
    let bytes = fs::read(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?;
    Ok((pyrite_formats::read(format, &bytes)?, path))
}

pub fn save_path(access: &FileAccess, p: &Path, doc: &Document) -> Result<(Format, PathBuf), CmdError> {
    let path = access.check_write(p)?;
    let format = format_of(&path)?;
    let bytes = pyrite_formats::write(format, doc)?;
    atomic_write(&path, &bytes).map_err(|e| CmdError::Failed(format!("couldn't save {}: {e}", p.display())))?;
    Ok((format, path))
}

/// Write to an exclusively created sibling, sync it, then rename over the destination.
/// The original stays intact until the new content is safely on disk.
pub fn atomic_write(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp = dest.with_file_name(format!(".pyrite-save-{}-{id}.tmp", std::process::id()));
    let result = (|| {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, dest)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pyrite-io-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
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
}
