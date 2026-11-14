//! The app on Android: its folders, its first vault, the window.

use std::path::{Path, PathBuf};

use pyrite_engine::model::Document;
use pyrite_engine::{FileAccess, Session};
use pyrite_ui::App;
use serde_json::json;
use winit::platform::android::activity::{AndroidApp, Rect};

/// The vault's folder, in the app's folder of the shared storage.
const VAULT: &str = "Pyrite";
/// Its first note, the first time.
const FIRST_NOTE: &str = "Welcome.md";

/// Start Pyrite in the activity Android hands over.
pub fn run(android: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("pyrite"),
    );
    // Android throws standard error away: Pyrite's diagnostics go to its log (`adb logcat`),
    // on while the app is young. Typed text shows by its length only (`log::params`).
    pyrite_engine::log::set_sink(|line| log::info!("{line}"));
    pyrite_engine::log::set_verbose(true);
    std::panic::set_hook(Box::new(|info| log::error!("{info}")));

    let internal = android.internal_data_path();
    if let Some(dir) = internal.clone() {
        pyrite_engine::io::set_app_dir(dir);
    }
    let shared = android.external_data_path().or(internal);
    let session = session(&android, shared.as_deref());
    let activity = android.clone();
    let options = eframe::NativeOptions { android_app: Some(android), ..Default::default() };
    let result = eframe::run_native(
        "Pyrite",
        options,
        Box::new(move |cc| {
            pyrite_ui::look::install_fonts(&cc.egui_ctx);
            Ok(Box::new(Mobile {
                app: App::new(session).fonts_installed().touch_screen(),
                focused: true,
                activity,
                safe: None,
            }))
        }),
    );
    if let Err(e) = result {
        log::error!("couldn't start: {e}");
    }
    // The window closed (Back at the first note, or Android ended the activity), the note
    // saved. Android may start the activity again in this same process, and winit makes one
    // event loop per process, never a second: the app would come back black. The process
    // ends instead; Android starts a new one next time.
    log::info!("closed");
    std::process::exit(0);
}

/// A session as on a computer (recent vaults, commands, snapshots, workspace, the system's
/// language), on the last vault opened, else on the app's own vault, made the first time.
fn session(android: &AndroidApp, shared: Option<&Path>) -> Session {
    let mut session = Session::new(Document::new());
    session.remember_vaults();
    session.remember_commands(None);
    session.keep_snapshots();
    session.remember_workspace();
    session.remember_language(language(android).as_deref());
    session.remember_spell();
    if session.run("vault.openLast", &json!({})).is_err() {
        match shared.map(first_vault) {
            Some(Ok(vault)) => {
                if let Err(e) = session.run("vault.open", &json!({"path": vault})) {
                    session.status = e.to_string();
                }
                if session.tab_is_empty() {
                    let _ = session.run("file.open", &json!({"path": FIRST_NOTE}));
                }
            }
            Some(Err(e)) => session.status = e,
            None => session.status = "Android gave the app no folder to keep notes in".into(),
        }
    }
    session
}

/// The app's vault (`<shared>/Pyrite`), with a first note when it is new.
fn first_vault(shared: &Path) -> Result<PathBuf, String> {
    let vault = shared.join(VAULT);
    let access = FileAccess::Unrestricted;
    pyrite_engine::io::ensure_folder(&access, &vault).map_err(|e| e.to_string())?;
    let note = vault.join(FIRST_NOTE);
    if !pyrite_engine::io::exists(&access, &note) {
        let text = pyrite_engine::sample::sample_document().plain_text();
        pyrite_engine::io::atomic_write(&note, text.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(vault)
}

/// The system's language as a tag (`fr-FR`), for the interface's.
fn language(android: &AndroidApp) -> Option<String> {
    let config = android.config();
    let language = config.language()?;
    Some(match config.country() {
        Some(country) => format!("{language}-{country}"),
        None => language,
    })
}

struct Mobile {
    app: App,
    /// Whether the window had the focus at the last frame.
    focused: bool,
    /// Android's activity, for the part of the window the system leaves to the app.
    activity: AndroidApp,
    /// The margins last given to egui (told to the log when they change).
    safe: Option<egui::SafeAreaInsets>,
}

/// The margins, in points, that the system's bars and the soft keyboard take from a window of
/// `width` × `height` pixels whose content Android places in `content` (pixels too): the app
/// draws on the whole window, under the status bar and the navigation bar. `None` before
/// Android has laid the content out.
fn insets(width: i32, height: i32, content: &Rect, pixels_per_point: f32) -> Option<egui::SafeAreaInsets> {
    if content.right <= content.left || content.bottom <= content.top || pixels_per_point <= 0.0 {
        return None;
    }
    let points = |pixels: i32| pixels.max(0) as f32 / pixels_per_point;
    Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left: points(content.left),
        top: points(content.top),
        right: points(width - content.right),
        bottom: points(height - content.bottom),
    }))
}

impl eframe::App for Mobile {
    /// Android may end an app it no longer shows, without warning: leaving it (another app,
    /// the home screen, the screen off) saves the open note and the workspace.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.app.logic(ctx);
        let focused = ctx.input(|i| i.focused);
        if self.focused && !focused {
            self.app.save_on_exit();
        }
        self.focused = focused;
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(window) = self.activity.native_window() {
            let ppp = ctx.pixels_per_point();
            let content = self.activity.content_rect();
            let safe = insets(window.width(), window.height(), &content, ppp);
            if safe != self.safe {
                log::info!("window {}x{}, content {content:?}: margins {safe:?}", window.width(), window.height());
                self.safe = safe;
            }
            if safe.is_some() {
                raw_input.safe_area_insets = safe;
            }
        }
        self.app.raw_input(ctx, raw_input);
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.app.save_on_exit();
    }
}
