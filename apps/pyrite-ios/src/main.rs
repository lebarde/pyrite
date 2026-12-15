//! Pyrite on iPhone and iPad: the same window as on a computer, started by winit inside
//! UIKit. `cargo xtask ios` builds the program and the `.app` bundle around it
//! ([docs/ios.md](../../../docs/ios.md)). On any other system this crate builds nothing.

#[cfg(target_os = "ios")]
mod ios;

/// The process's entry point on iOS: the folders, the logs, then the window. winit runs
/// `UIApplicationMain` inside `run_native` and never returns from it.
#[cfg(target_os = "ios")]
fn main() {
    logging();
    // The app's own folder: what Pyrite keeps (the recent vaults, the workspace), under
    // Application Support, as the system asks for an app's data.
    if let Some(home) = pyrite_engine::io::home() {
        let support = home.join("Library/Application Support/Pyrite");
        if std::fs::create_dir_all(&support).is_ok() && !pyrite_engine::io::set_app_dir(support) {
            log::error!("the app's folder was already set");
        }
    }
    ios::run();
}

/// On any other system: nothing to start.
#[cfg(not(target_os = "ios"))]
fn main() {}

/// Standard error is the one place the simulator's log shows the app's lines
/// (`xcrun simctl launch --console-pty`). Pyrite's diagnostics and the engine's go there, on
/// while the app is young (`pyrite_engine::log`); typed text shows by its length only.
#[cfg(target_os = "ios")]
fn logging() {
    struct Stderr;
    impl log::Log for Stderr {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            metadata.level() <= log::Level::Info
        }
        fn log(&self, record: &log::Record) {
            if self.enabled(record.metadata()) {
                // Not `eprintln!`: it panics when standard error can't be written.
                use std::io::Write;
                let _ = writeln!(std::io::stderr(), "pyrite {} {}", record.level(), record.args());
            }
        }
        fn flush(&self) {}
    }
    static LOGGER: Stderr = Stderr;
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    pyrite_engine::log::mark_start();
    pyrite_engine::cmd::about::set_build(pyrite_build::ID);
    pyrite_engine::log::set_sink(|line| log::info!("{line}"));
    pyrite_engine::log::set_verbose(true);
    std::panic::set_hook(Box::new(|info| log::error!("{info}")));
}
