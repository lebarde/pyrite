//! The file system [`crate::io`] stands on: the system's on a computer, a memory one on the web
//! (`crate::memfs`), where `std::fs` only answers errors and `Path::exists` always no. The
//! same names either way, so `io` is one code.

#[cfg(target_arch = "wasm32")]
pub use crate::memfs::*;

#[cfg(not(target_arch = "wasm32"))]
pub use std::fs::{
    Metadata, canonicalize, copy, create_dir, create_dir_all, metadata, read, read_dir, remove_dir_all, remove_file,
    rename, symlink_metadata,
};

// (Only `io`'s tests write directly.)
#[cfg(all(test, not(target_arch = "wasm32")))]
pub use std::fs::write;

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
