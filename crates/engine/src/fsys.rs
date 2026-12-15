//! The file system [`crate::io`] stands on: the system's on a computer, a memory one on the web
//! (`crate::memfs`), where `std::fs` only answers errors and `Path::exists` always no. The
//! same names either way, so `io` is one code.

#[cfg(target_arch = "wasm32")]
pub use crate::memfs::*;

#[cfg(not(target_arch = "wasm32"))]
pub use std::fs::{
    Metadata, copy, create_dir, create_dir_all, metadata, read, read_dir, remove_dir_all, remove_file, rename,
    symlink_metadata,
};

// (Only `io`'s tests write directly.)
#[cfg(all(test, not(target_arch = "wasm32")))]
pub use std::fs::write;

/// A verbatim Windows path (`\\?\C:\…`) in its plain form (`C:\…`), when that form names
/// the same file: a drive's absolute path, shorter than Windows' old limit, no part a device
/// name (`NUL`, `COM1`…) or ending with a dot or a space, which the plain form would change.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn plain_windows_path(p: &str) -> Option<&str> {
    let rest = p.strip_prefix(r"\\?\")?;
    let bytes = rest.as_bytes();
    let drive = bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.get(1) == Some(&b':')
        && bytes.get(2) == Some(&b'\\');
    if !drive || rest.len() >= 260 || rest.contains('/') {
        return None;
    }
    let device = |part: &str| {
        let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes().get(3).is_some_and(|d| (b'1'..=b'9').contains(d)))
    };
    let parts = rest.get(3..).unwrap_or("").split('\\').filter(|part| !part.is_empty());
    for part in parts {
        if part == "." || part == ".." || part.ends_with('.') || part.ends_with(' ') || device(part) {
            return None;
        }
    }
    Some(rest)
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::fs::OpenOptions;
    use std::io::{Read, Write};
    use std::path::Path;

    pub fn exists(p: &Path) -> bool {
        p.exists()
    }

    pub fn is_dir(p: &Path) -> bool {
        p.is_dir()
    }

    pub fn is_file(p: &Path) -> bool {
        p.is_file()
    }

    pub fn current_dir() -> std::io::Result<std::path::PathBuf> {
        std::env::current_dir()
    }

    /// The path with its links followed, as the system writes it for people: on Windows,
    /// without the `\\?\` that `std::fs::canonicalize` puts before it, which the terminal's
    /// shells, other programs and the paths Pyrite shows would carry (`cmd.exe` can't start in
    /// such a folder). Kept where the plain form would mean something else.
    pub fn canonicalize(p: impl AsRef<Path>) -> std::io::Result<std::path::PathBuf> {
        let c = std::fs::canonicalize(p)?;
        if cfg!(windows)
            && let Some(plain) = c.to_str().and_then(super::plain_windows_path)
        {
            return Ok(std::path::PathBuf::from(plain));
        }
        Ok(c)
    }

    /// Make the folder `p` (and those above it), readable by its owner only on Unix.
    pub fn create_private_dir(p: &Path) -> std::io::Result<()> {
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b.create(p)
    }

    /// Give `to` the rights `from` has (a note readable by its owner only stays so when it is
    /// saved through a new file); nothing when `from` isn't there.
    pub fn keep_permissions(from: &Path, to: &Path) -> std::io::Result<()> {
        match std::fs::metadata(from) {
            Ok(meta) => std::fs::set_permissions(to, meta.permissions()),
            Err(_) => Ok(()),
        }
    }

    /// Who is running, for names no other process picks.
    pub fn process_id() -> u32 {
        std::process::id()
    }

    /// Write a new file, and see it on the disk: a file already there is an error.
    pub fn write_new(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
        write_with(OpenOptions::new().write(true).create_new(true), p, bytes)
    }

    /// [`write_new`], for its owner's eyes only (on Unix).
    pub fn write_new_secret(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        write_with(&options, p, bytes)
    }

    fn write_with(options: &OpenOptions, p: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let mut f = options.open(p)?;
        f.write_all(bytes)?;
        f.sync_all()
    }

    /// The first `max` bytes of a file.
    pub fn read_head(p: &Path, max: usize) -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::with_capacity(max.min(64 * 1024));
        std::fs::File::open(p)?.take(max as u64).read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[cfg(test)]
mod tests {
    use super::plain_windows_path as plain;

    /// Windows' verbatim paths lose their `\\?\` where the plain path names the same file.
    #[test]
    fn a_verbatim_windows_path_is_shown_plain_where_it_can_be() {
        assert_eq!(plain(r"\\?\C:\Users\Ana\Notes"), Some(r"C:\Users\Ana\Notes"));
        assert_eq!(plain(r"\\?\d:\"), Some(r"d:\"));
        assert_eq!(plain(r"C:\Users"), None, "already plain");
        assert_eq!(plain(r"\\?\UNC\server\share"), None);
        assert_eq!(plain(r"\\?\C:\notes\nul.md"), None, "a device name");
        assert_eq!(plain(r"\\?\C:\notes\Com3"), None);
        assert_eq!(plain(r"\\?\C:\notes\COM0"), Some(r"C:\notes\COM0"));
        assert_eq!(plain(r"\\?\C:\notes\trailing."), None);
        assert_eq!(plain(r"\\?\C:\notes\trailing "), None);
        let long = format!(r"\\?\C:\{}", "a".repeat(300));
        assert_eq!(plain(&long), None, "past the old limit");
    }
}
