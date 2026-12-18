//! The app on Android: its folders, its first vault, the window.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use pyrite_engine::chat::{Key, Server};
use pyrite_engine::model::Document;
use pyrite_engine::{FileAccess, Session};
use pyrite_harness_rig::RigAgent;
use pyrite_ui::App;
use serde_json::json;
use winit::platform::android::activity::{AndroidApp, Rect};

/// The vault's folder, in the app's folder of the shared storage.
const VAULT: &str = "Pyrite";
/// Its first note, the first time.
const FIRST_NOTE: &str = "Welcome.md";

/// Start Pyrite in the activity Android hands over.
pub fn run(android: AndroidApp) {
    pyrite_engine::log::mark_start();
    pyrite_engine::cmd::about::set_build(pyrite_build::ID);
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
    // The app's own folders: a vault elsewhere needs the access to all files.
    let own: Vec<PathBuf> = [android.external_data_path(), internal.clone()].into_iter().flatten().collect();
    let shared = android.external_data_path().or_else(|| internal.clone());
    let session = session(&android, shared.as_deref());
    let activity = android.clone();
    // eframe saves through `App::save` when Android suspends the window (and on exit): its
    // storage file sits in the app's own folder, so the save reaches the notes at once.
    let storage = internal.as_ref().map(|dir| dir.join("eframe.ron"));
    let options = eframe::NativeOptions { android_app: Some(android), persistence_path: storage, ..Default::default() };
    let result = eframe::run_native(
        "Pyrite",
        options,
        Box::new(move |cc| {
            pyrite_ui::look::install_fonts(&cc.egui_ctx);
            let drawn = Arc::new(Mutex::new(None));
            watch_the_room(activity.clone(), cc.egui_ctx.clone(), Arc::clone(&drawn));
            crate::java::start_typing(&activity, &cc.egui_ctx);
            // A new vault: in the device's Documents (recommended, as Obsidian), or the app's.
            let places = (crate::java::documents_folder(&activity), activity.external_data_path());
            let mut app =
                App::new(session).fonts_installed().touch_screen().own_folders(own).vault_places(places.0, places.1);
            app.files_access_granted(crate::java::all_files_access(&activity));
            app.keyboard_for_terminals(crate::java::terminal_keyboard(&activity));
            app.connect = Some(Box::new(|model, ctx| {
                let ctx = ctx.clone();
                let Server { address, key } = &model.server;
                // Without a key, a word: some servers want one, whatever it is.
                let key = key.as_ref().map_or("none", Key::reveal);
                Box::new(RigAgent::open_ai(address, key, &model.name, move || ctx.request_repaint()))
            }));
            app.offered = Some(Box::new(|server, ctx| {
                let ctx = ctx.clone();
                let key = server.key.as_ref().map(Key::reveal);
                pyrite_harness_rig::offered(&server.address, key, move || ctx.request_repaint())
            }));
            Ok(Box::new(Mobile {
                app,
                focused: true,
                activity,
                safe: None,
                drawn,
                keyboard: None,
                raw: None,
                keyboard_wrote: false,
                touched: false,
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

/// How often the room Android leaves the app is looked at.
const ROOM_WATCH: std::time::Duration = std::time::Duration::from_millis(100);

/// The room Android leaves the app in its window (`content_rect`), in pixels: left, top,
/// right, bottom.
type Room = (i32, i32, i32, i32);

fn room(activity: &AndroidApp) -> Room {
    let r = activity.content_rect();
    (r.left, r.top, r.right, r.bottom)
}

/// Redraw the window when the room Android leaves it is not the one the last frame was drawn
/// in (`drawn`): the soft keyboard shows or hides (the window shrinks above it), the screen
/// turns. Android tells winit, which doesn't pass it on (`ContentRectChanged`, a "TODO" in
/// winit 0.30): without a frame, the toolbar would stay under the keyboard until the next
/// touch. A small thread looks at the room ten times a second and asks for a frame when it
/// differs; looking costs a lock, not a frame. Against the frame's room, not its own last
/// look: the keyboard hidden and shown again within a tenth of a second (a touch on the note
/// asks for it again) may leave a frame drawn in between.
fn watch_the_room(activity: AndroidApp, ctx: egui::Context, drawn: Arc<Mutex<Option<Room>>>) {
    let spawned = std::thread::Builder::new().name("room".into()).spawn(move || {
        let mut asked = None;
        loop {
            std::thread::sleep(ROOM_WATCH);
            let now = Some(room(&activity));
            let stale = drawn.lock().is_ok_and(|d| *d != now);
            // Once until a frame is drawn in it: a window not drawn (the app in the
            // background) isn't asked again and again.
            if !stale {
                asked = None;
            } else if asked != now {
                asked = now;
                ctx.request_repaint();
            }
        }
    });
    if let Err(e) = spawned {
        log::error!("couldn't watch the window's room: {e}");
    }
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
    session.remember_chat();
    session.remember_terminal();
    // Translate, and the other apps that act on a selected text: in the text bar.
    session.text_apps = crate::java::text_apps(android);
    if session.run("vault.openLast", &json!({})).is_err() {
        match shared.map(first_vault) {
            Some(Ok(vault)) => {
                // No vault opened before (the first launch): nothing went wrong, the status bar
                // doesn't say otherwise.
                session.status.clear();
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
    /// The room the last frame was drawn in, for [`watch_the_room`].
    drawn: Arc<Mutex<Option<Room>>>,
    /// Whether the window last wanted the soft keyboard (`None`: not asked yet).
    keyboard: Option<bool>,
    /// Whether the keyboard last was told its text is raw (`None`: not told yet).
    raw: Option<bool>,
    /// This frame's input: whether the soft keyboard wrote, and whether a touch came, which
    /// decide whether it starts afresh (`pyrite_ui::soft_keyboard_restart`).
    keyboard_wrote: bool,
    touched: bool,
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

/// Below the room Android leaves the app, more than this share of the window's height is the
/// soft keyboard's (the navigation bar takes a few hundredths; a keyboard, a third or more).
const KEYBOARD_SHARE: f32 = 0.15;

/// Whether the soft keyboard shows, from the room Android leaves above it in a window `height`
/// pixels high.
fn keyboard_shown(height: i32, content: &Rect) -> bool {
    content.bottom > content.top && (height - content.bottom) as f32 > height as f32 * KEYBOARD_SHARE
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
        // Back from elsewhere (Android's setting for the access to all files, perhaps).
        if !self.focused && focused {
            // Android may show the keyboard by itself as the window gets the focus back, after
            // the note let it go (pyrite_ui releases it then): the next frame tells the system
            // again what the note wants, hidden until it is touched (owner's request,
            // 2026-12-17; the manifest's `stateAlwaysHidden` asks the same of Android).
            self.keyboard = None;
            self.app.files_access_granted(crate::java::all_files_access(&self.activity));
            // The owner may have turned a keyboard for terminals on, or picked another, meanwhile.
            self.app.keyboard_for_terminals(crate::java::terminal_keyboard(&self.activity));
        }
        self.focused = focused;
        if self.app.take_files_access_request() {
            crate::java::ask_all_files_access(&self.activity);
        }
        if self.app.take_keyboard_chooser_request() {
            crate::java::choose_keyboard(&self.activity);
        }
        if let Some(asked) = self.app.take_text_action() {
            crate::java::process_text(&self.activity, asked.app, &asked.text, !asked.editable);
        }
        if let Some(note) = self.app.take_share_request() {
            crate::java::share(&self.activity, &note.title, &note.text);
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
        // The words before the note's caret, which the keyboard's copy of the text starts with
        // (none when this frame drew no note's caret: a search field's starts empty). Its copy
        // is taken again once the caret moved, or the text changed, by anything but the keyboard,
        // and after a touch: told after the frame, which placed the caret.
        let now = pyrite_ui::take_caret_context(ui.ctx());
        // Once a frame, should egui draw it twice.
        let touched = std::mem::take(&mut self.touched);
        let was = crate::java::set_caret_before(now.clone());
        if pyrite_ui::soft_keyboard_restart(was.as_deref(), now.as_deref(), self.keyboard_wrote, touched) {
            crate::java::forget_typed(&self.activity);
        }
        // The kind of text the note asks for, told to the keyboard before it shows: a terminal's
        // and a password's are raw (no capitals, corrections or suggestions).
        let purpose = ui.ctx().output(|o| o.ime.as_ref().map(|i| i.purpose));
        if let Some(purpose) = purpose {
            let raw = matches!(purpose, egui::IMEPurpose::Terminal | egui::IMEPurpose::Password);
            if self.raw != Some(raw) {
                self.raw = Some(raw);
                crate::java::raw_text(&self.activity, raw);
            }
        }
        // The keyboard over the Java class's field, which the keyboard writes in: NativeActivity
        // would show it over its own view, which takes no text. What the note asks is decided by
        // pyrite_ui (`soft_keyboard_call`), the interrupt it asks taken there.
        let (wants, call) = pyrite_ui::soft_keyboard_call(ui.ctx(), self.keyboard);
        self.keyboard = Some(wants);
        if let Some(show) = call {
            crate::java::keyboard(&self.activity, show);
        }
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(window) = self.activity.native_window() {
            let ppp = ctx.pixels_per_point();
            let content = self.activity.content_rect();
            if let Ok(mut drawn) = self.drawn.lock() {
                *drawn = Some((content.left, content.top, content.right, content.bottom));
            }
            let safe = insets(window.width(), window.height(), &content, ppp);
            if safe != self.safe {
                log::info!("window {}x{}, content {content:?}: margins {safe:?}", window.width(), window.height());
                self.safe = safe;
            }
            if safe.is_some() {
                raw_input.safe_area_insets = safe;
            }
            self.app.soft_keyboard_shown(keyboard_shown(window.height(), &content));
        }
        // A touch may move the caret: the keyboard starts afresh after this frame (`ui`), so it
        // won't correct its text where the caret no longer is.
        self.touched = raw_input.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::PointerButton { pressed: true, .. }
                    | egui::Event::Touch { phase: egui::TouchPhase::Start, .. }
            )
        });
        let typed = crate::java::take_typed();
        self.keyboard_wrote = !typed.is_empty();
        raw_input.events.extend(typed);
        self.app.raw_input(ctx, raw_input);
    }
    /// Android suspends the window when the app leaves the screen (its surface goes): eframe
    /// calls this then, straight from the lifecycle, without a frame. The storage itself is
    /// not used, only the save.
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.app.save_on_exit();
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.app.save_on_exit();
    }
}
