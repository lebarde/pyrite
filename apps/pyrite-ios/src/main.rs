//! Pyrite on iPhone and iPad: the same window as on a computer, started by winit inside
//! UIKit. `cargo xtask ios` builds the program and the `.app` bundle around it
//! ([docs/ios.md](../../../docs/ios.md)). On any other system this crate builds nothing.

#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "ios")]
mod keyboard;
#[cfg(any(target_os = "ios", test))]
mod selftest;
#[cfg(target_os = "ios")]
mod share;
// Only the keyboard uses it on iOS: on the other systems it is tested alone.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
#[cfg(any(target_os = "ios", test))]
mod typing;

/// The process's entry point on iOS: the folders, the logs, then the window. winit runs
/// `UIApplicationMain` inside `run_native` and never returns from it.
#[cfg(target_os = "ios")]
fn main() {
    // The app's own folder: what Pyrite keeps (the recent vaults, the workspace), under
    // Application Support, as the system asks for an app's data.
    let support = pyrite_engine::io::home().map(|home| home.join("Library/Application Support/Pyrite"));
    if let Some(dir) = &support {
        let _ = std::fs::create_dir_all(dir);
    }
    logging(support.as_deref());
    if let Some(dir) = support
        && !pyrite_engine::io::set_app_dir(dir)
    {
        log::error!("the app's folder was already set");
    }
    ios::run();
}

/// On any other system: nothing to start.
#[cfg(not(target_os = "ios"))]
fn main() {}

/// Pyrite's diagnostics go to standard error (the simulator's console, `xcrun simctl launch
/// --console-pty`) and to `pyrite.log` in the app's folder, written at once: a crash keeps
/// what was logged before it. Typed text shows by its length only (`pyrite_engine::log`).
#[cfg(target_os = "ios")]
fn logging(folder: Option<&std::path::Path>) {
    use std::fs::File;
    use std::io::Write;
    use std::sync::Mutex;

    struct Both {
        file: Mutex<Option<File>>,
    }
    impl log::Log for Both {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            metadata.level() <= log::Level::Info
        }
        fn log(&self, record: &log::Record) {
            if !self.enabled(record.metadata()) {
                return;
            }
            let line = format!("pyrite {} {}\n", record.level(), record.args());
            // Not `eprintln!`: it panics when standard error can't be written.
            let _ = std::io::stderr().write_all(line.as_bytes());
            if let Ok(mut file) = self.file.lock()
                && let Some(file) = file.as_mut()
            {
                let _ = file.write_all(line.as_bytes());
            }
        }
        fn flush(&self) {}
    }
    static LOGGER: Both = Both { file: Mutex::new(None) };
    if let Some(dir) = folder
        && let Ok(file) = File::create(dir.join("pyrite.log"))
        && let Ok(mut slot) = LOGGER.file.lock()
    {
        *slot = Some(file);
    }
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    pyrite_engine::log::mark_start();
    pyrite_engine::cmd::about::set_build(pyrite_build::ID);
    pyrite_engine::log::set_sink(|line| log::info!("{line}"));
    pyrite_engine::log::set_verbose(true);
    std::panic::set_hook(Box::new(|info| log::error!("{info}")));
}
