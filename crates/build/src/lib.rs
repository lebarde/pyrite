//! The build's identifier, shown beside the version (Help, Release Notes, Debug Information,
//! `--version`): the commit it was built from, 10 hex digits, with `-dirty` when tracked files
//! were changed since; `None` without Git (a source archive) unless the packager names it in
//! `PYRITE_BUILD` (the Nix flake does: its source has no `.git`).
//!
//! Only the apps depend on this crate: it is built again whenever a source file changes (to
//! see `-dirty` come and go), which would rebuild a library under it each time; the apps,
//! linked again anyway, hand it to the engine (`pyrite_engine::about::set_build`).

/// The build's identifier, e.g. `3f2a9c1d4e` or `3f2a9c1d4e-dirty`.
pub const ID: Option<&str> = option_env!("PYRITE_BUILD_ID");
