//! Pyrite on Android: the same window as on a computer, started by Android's own
//! `NativeActivity`, with one small Java class over it for the soft keyboard's text
//! (`packaging/android/java`). The vault is a folder of the app's on the shared
//! storage (`Android/data/fr.garamond.pyrite/files/Pyrite`, reachable over USB); the recent
//! vaults, the workspace and the snapshots are kept in the app's internal folder. The APK is
//! made by `cargo xtask android` ([docs/android.md](../../../docs/android.md)). On any other
//! system this crate builds nothing.

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod java;

/// Where Android starts the app: it looks this name up in the library, so it is exported
/// unmangled. One of Pyrite's few `unsafe` (the owner's decision, 2026-11-12; the others, in
/// `java.rs`, take the activity for Java and register the keyboard's function), checked by
/// `cargo xtask layers` (`UNSAFE_ALLOWED`): `no_mangle` is unsafe because two exported items of
/// the same name would clash, which a single entry point can't.
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    android::run(app);
}
