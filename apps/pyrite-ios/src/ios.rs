//! The window on iOS: a session as on a computer, opened on the app's vault (made the first
//! time in Documents, which Files shows), and the eframe wrapper that hands each frame to
//! `pyrite_ui`.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pyrite_engine::chat::{Key, Server};
use pyrite_engine::model::Document;
use pyrite_engine::{FileAccess, Session};
use pyrite_harness_rig::RigAgent;
use pyrite_ui::App;
use serde_json::json;

use crate::keyboard::{self, View};
use crate::{selftest, share};

/// The vault's folder, in the app's Documents folder.
const VAULT: &str = "Pyrite";
/// Its first note, the first time.
const FIRST_NOTE: &str = "Welcome.md";

/// Start the window (it runs until the app ends: iOS ends a process it no longer needs).
pub fn run() {
    let home = pyrite_engine::io::home();
    let documents = home.as_ref().map(|h| h.join("Documents"));
    let session = session(documents.as_deref());
    // The keyboard's height follows UIKit's notifications (the window's content stays above it).
    keyboard::watch();
    let note = documents.as_ref().map(|d| d.join(VAULT).join(FIRST_NOTE)).unwrap_or_default();
    let selftest = std::env::var_os("PYRITE_IOS_SELFTEST").map(|_| {
        log::info!("selftest: typing starts {SELFTEST_START} s after the launch");
        SelfTest { steps: script(), wait: 0, note, begun: false, left: false, saved_on_leaving: false }
    });
    // eframe saves through `App::save` when UIKit suspends the app; its storage file sits in
    // the app's own folder.
    let storage = home.map(|h| h.join("Library/Application Support/Pyrite/eframe.ron"));
    let options =
        eframe::NativeOptions { persistence_path: storage, wgpu_options: wgpu_options(), ..Default::default() };
    let own: Vec<PathBuf> = documents.iter().cloned().collect();
    let result = eframe::run_native(
        "Pyrite",
        options,
        Box::new(move |cc| {
            pyrite_ui::look::install_fonts(&cc.egui_ctx);
            let mut app = App::new(session).fonts_installed().touch_screen().own_folders(own);
            // The text typed before leaving is saved only when the app leaves, not by the autosave.
            app.autosave = selftest.is_none();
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
            if selftest.is_some() {
                // An idle window draws no frame, and the self-test runs in frames: a thread asks
                // for one every 100 ms (egui's context may be used from any thread).
                let ctx = cc.egui_ctx.clone();
                std::thread::spawn(move || {
                    loop {
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        ctx.request_repaint();
                    }
                });
            }
            Ok(Box::new(Phone { app, selftest, safe_area: None, view: None, returns: false, sharing: None }))
        }),
    );
    if let Err(e) = result {
        log::error!("couldn't start: {e}");
    }
    log::info!("closed");
}

/// A session as on a computer (recent vaults, commands, snapshots, workspace), on the last
/// vault opened, else on the app's vault in Documents, made the first time.
fn session(documents: Option<&Path>) -> Session {
    let mut session = Session::new(Document::new());
    session.remember_vaults();
    session.remember_commands(None);
    session.keep_snapshots();
    session.remember_workspace();
    session.remember_language(sys_locale::get_locale().as_deref());
    session.remember_spell();
    session.remember_chat();
    if session.run("vault.openLast", &json!({})).is_err() {
        match documents.map(first_vault) {
            Some(Ok(vault)) => {
                // No vault opened before (the first launch): nothing went wrong.
                session.status.clear();
                if let Err(e) = session.run("vault.open", &json!({"path": vault})) {
                    session.status = e.to_string();
                }
                if session.tab_is_empty() {
                    let _ = session.run("file.open", &json!({"path": FIRST_NOTE}));
                }
            }
            Some(Err(e)) => session.status = e,
            None => session.status = "iOS gave the app no folder to keep notes in".into(),
        }
    }
    session
}

/// The app's vault (`<Documents>/Pyrite`), with a first note when it is new.
fn first_vault(documents: &Path) -> Result<PathBuf, String> {
    let vault = documents.join(VAULT);
    let access = FileAccess::Unrestricted;
    pyrite_engine::io::ensure_folder(&access, &vault).map_err(|e| e.to_string())?;
    let note = vault.join(FIRST_NOTE);
    if !pyrite_engine::io::exists(&access, &note) {
        let text = pyrite_engine::sample::sample_document().plain_text();
        pyrite_engine::io::atomic_write(&note, text.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(vault)
}

/// The GPU the device asks for: wgpu's defaults ask for more inter-stage shader variables (16)
/// than a simulator's Metal reports (15), and wgpu then refuses the device. The device takes
/// all the adapter's limits, which it always accepts.
fn wgpu_options() -> eframe::WgpuConfiguration {
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.device_descriptor = Arc::new(|adapter| eframe::wgpu::DeviceDescriptor {
        label: Some("pyrite"),
        required_limits: adapter.limits(),
        ..Default::default()
    });
    eframe::WgpuConfiguration { wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(setup), ..Default::default() }
}

struct Phone {
    app: App,
    selftest: Option<SelfTest>,
    /// The system's safe area, as egui-winit last gave it (it changes on a resize only).
    safe_area: Option<egui::SafeAreaInsets>,
    /// The window's view, once the window exists (the keyboard's text goes to it).
    view: Option<View>,
    /// Whether winit's `insertText:` is replaced (Return is taken from the keyboard).
    returns: bool,
    /// A share sheet waiting for the keyboard to be gone: when it shows, and the note's text.
    sharing: Option<(std::time::Instant, String)>,
}

/// The share sheet waits this long after the keyboard goes down (UIKit drops it a moment later).
const SHARE_DELAY: std::time::Duration = std::time::Duration::from_millis(600);

/// The self-test starts this many seconds after the launch: after the CI's first screenshot.
const SELFTEST_START: f64 = 45.0;

/// The self-test's steps (one a frame, or as the frames they wait for): the text the keyboard
/// sends to the view (Return included), Backspace, the save, the check of the saved note
/// (`selftest.rs`), then the text left unsaved and the share sheet.
fn script() -> VecDeque<Step> {
    VecDeque::from([
        Step::Run("workspace.focusEditor"),
        Step::Wait(30),
        Step::Run("caret.docEnd"),
        Step::Wait(5),
        Step::Insert("\n"),
        Step::Wait(5),
        Step::Insert(selftest::TYPED),
        Step::Wait(5),
        Step::Insert("\n"),
        Step::Wait(5),
        Step::Insert(selftest::DELETED),
        Step::Wait(5),
        Step::Delete,
        Step::Wait(60),
        Step::Save,
        Step::Check,
        Step::Insert(selftest::LEFT),
        Step::Wait(5),
        Step::Ready,
        Step::Share,
    ])
}

enum Step {
    /// A command, as the palette or a shortcut runs it.
    Run(&'static str),
    /// A key pressed and released (with Ctrl or not).
    Press(egui::Key, bool),
    /// Text given to the view's `insertText:`, as the keyboard gives it (a "\n" is Return).
    Insert(&'static str),
    /// Backspace, given to the view's `deleteBackward`, as the keyboard gives it.
    Delete,
    /// Frames to wait.
    Wait(u32),
    Save,
    /// Reads the note and logs `selftest ok` or `selftest failed: …`.
    Check,
    /// Logs `selftest ready to leave`: the CI backgrounds the app now, with the text unsaved.
    Ready,
    /// `file.share` on the open note: the share sheet.
    Share,
}

struct SelfTest {
    steps: VecDeque<Step>,
    wait: u32,
    note: PathBuf,
    begun: bool,
    /// The app is told to leave: its save on leaving is logged from now on.
    left: bool,
    /// The app has saved as it left the screen (the share waits for it).
    saved_on_leaving: bool,
}

impl SelfTest {
    fn drive(&mut self, app: &mut App, ctx: &egui::Context, raw: &mut egui::RawInput, view: Option<&View>) {
        if !self.begun {
            if pyrite_engine::log::since_start().is_some_and(|s| s >= SELFTEST_START) {
                self.begun = true;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
                return;
            }
        }
        if self.wait > 0 {
            self.wait -= 1;
            ctx.request_repaint();
            return;
        }
        let Some(step) = self.steps.pop_front() else { return };
        match step {
            Step::Run(id) => app.run(id, json!({})),
            Step::Press(key, ctrl) => {
                raw.events.push(key_event(key, true, ctrl));
                raw.events.push(key_event(key, false, ctrl));
            }
            Step::Insert(text) => match view {
                Some(view) => keyboard::type_text(view, text),
                None => log::error!("selftest: no view to type into"),
            },
            Step::Delete => match view {
                Some(view) => keyboard::delete_backward(view),
                None => log::error!("selftest: no view to delete in"),
            },
            Step::Wait(frames) => self.wait = frames,
            Step::Save => app.save_now(),
            Step::Check => {
                let checked = std::fs::read_to_string(&self.note)
                    .map_err(|e| e.to_string())
                    .and_then(|text| selftest::verdict(&text));
                match checked {
                    Ok(()) => log::info!("selftest ok"),
                    Err(e) => log::error!("selftest failed: {e}"),
                }
            }
            Step::Ready => {
                self.left = true;
                log::info!("selftest ready to leave");
            }
            // After the app has left and come back: the note's text went out with the save on leaving.
            Step::Share => {
                if self.saved_on_leaving {
                    app.run("file.share", json!({}));
                } else {
                    self.steps.push_front(Step::Share);
                }
            }
        }
        if !self.steps.is_empty() {
            ctx.request_repaint();
        }
    }
}

fn key_event(key: egui::Key, pressed: bool, ctrl: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers { ctrl, command: ctrl, ..Default::default() },
    }
}

impl eframe::App for Phone {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.app.logic(ctx);
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if self.view.is_none() {
            self.view = View::of(frame);
        }
        // The view exists, so winit has made its class: Return is counted from now on.
        if self.view.is_some() && !self.returns {
            self.returns = keyboard::install_return();
            if !self.returns {
                log::error!("the keyboard's Return couldn't be taken over: winit's view class is missing");
            }
        }
        self.app.ui(ui);
        if let Some(note) = self.app.take_share_request() {
            match &self.view {
                Some(view) => {
                    share::hide_keyboard(view);
                    self.sharing = Some((std::time::Instant::now() + SHARE_DELAY, note.text));
                    ui.ctx().request_repaint_after(SHARE_DELAY);
                    // The note's field gives up its focus, so it asks for no keyboard next frame
                    // (a touch of the note asks for it again, as after the system's Back).
                    ui.ctx().memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                }
                None => log::error!("the share sheet has no window"),
            }
        }
        if let (Some((due, text)), Some(view)) = (&self.sharing, &self.view)
            && std::time::Instant::now() >= *due
        {
            share::present(view, text);
            self.sharing = None;
        }
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let height = keyboard::height();
        if raw.safe_area_insets.is_some() {
            self.safe_area = raw.safe_area_insets;
        }
        if let Some(system) = self.safe_area {
            // The keyboard covers the bottom of the window: the content ends at its top.
            let mut insets = system;
            insets.0.bottom = system.0.bottom.max(height);
            raw.safe_area_insets = Some(insets);
        }
        // Each Return the keyboard pressed is an Enter key, pressed and released.
        for _ in 0..keyboard::take_returns() {
            raw.events.push(key_event(egui::Key::Enter, true, false));
            raw.events.push(key_event(egui::Key::Enter, false, false));
        }
        self.app.soft_keyboard_shown(height > 0.0);
        self.app.raw_input(ctx, raw);
        if let Some(test) = self.selftest.as_mut() {
            test.drive(&mut self.app, ctx, raw, self.view.as_ref());
        }
    }
    /// UIKit suspends the app when it leaves the screen: the open note and the workspace are
    /// saved then, straight from the lifecycle.
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        let unsaved = self.app.session.tab.dirty;
        if let Some(test) = self.selftest.as_mut()
            && test.left
        {
            log::info!("selftest: leaving with unsaved text: {unsaved}");
            test.saved_on_leaving = true;
        }
        self.app.save_on_exit();
    }
    fn on_exit(&mut self) {
        self.app.save_on_exit();
    }
    /// eframe also saves on a timer: in the self-test only the save on leaving (and the exit)
    /// may save the text, so the check proves what the suspension did.
    fn auto_save_interval(&self) -> std::time::Duration {
        if self.selftest.is_some() {
            std::time::Duration::from_secs(86_400)
        } else {
            std::time::Duration::from_secs(30)
        }
    }
}
