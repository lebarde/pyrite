//! Finds the build's identifier (see `src/lib.rs`): `PYRITE_BUILD` if set, else Git's commit,
//! `-dirty` after it when a tracked file differs from it.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=PYRITE_BUILD");
    let id = match std::env::var("PYRITE_BUILD") {
        Ok(given) if !given.trim().is_empty() => Some(given.trim().to_string()),
        _ => from_git(),
    };
    if let Some(id) = id {
        println!("cargo:rustc-env=PYRITE_BUILD_ID={id}");
    }
}

/// Git's answer to `args`, run in this crate's folder; `None` if Git is missing or fails.
fn git(args: &[&str]) -> Option<String> {
    let dir = std::env::var_os("CARGO_MANIFEST_DIR")?;
    // No optional lock: `git status` would otherwise write the index, which is watched.
    let out = Command::new("git").env("GIT_OPTIONAL_LOCKS", "0").current_dir(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn from_git() -> Option<String> {
    let top = PathBuf::from(git(&["rev-parse", "--show-toplevel"])?);
    let git_dir = PathBuf::from(git(&["rev-parse", "--absolute-git-dir"])?);
    // Run again when the commit changes (HEAD, a branch moved, a file staged)…
    for p in ["HEAD", "index", "refs", "packed-refs"] {
        watch(&git_dir.join(p));
    }
    // …and when a source changes: it may make the build dirty, or clean again.
    for p in ["Cargo.toml", "Cargo.lock", "CHANGELOG.md", "crates", "apps", "assets", "xtask"] {
        watch(&top.join(p));
    }
    let commit = git(&["rev-parse", "--short=10", "HEAD"])?;
    let changed = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    Some(if changed { format!("{commit}-dirty") } else { commit })
}

/// Cargo looks at a folder's every file. A path that doesn't exist isn't watched: Cargo would
/// run this script at each build.
fn watch(path: &Path) {
    if path.exists() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}
