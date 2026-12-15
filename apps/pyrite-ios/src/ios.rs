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

use crate::{keyboard, selftest};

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
        SelfTest { steps: script(), wait: 0, note, begun: false }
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
            Ok(Box::new(Phone { app, selftest, safe_area: None }))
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
}

/// The self-test starts this many seconds after the launch: after the CI's first screenshot.
const SELFTEST_START: f64 = 45.0;

/// The self-test's steps (one a frame): the commands and events the user's own actions send, then
/// the save, then the check of the saved note (`selftest.rs`).
fn script() -> VecDeque<Step> {
    VecDeque::from([
        Step::Run("workspace.focusEditor"),
        Step::Wait(30),
        Step::Press(egui::Key::End, true),
        Step::Press(egui::Key::Enter, false),
        Step::Type(selftest::TYPED),
        Step::Press(egui::Key::Enter, false),
        Step::Type(selftest::DELETED),
        Step::Press(egui::Key::Backspace, false),
        Step::Wait(60),
        Step::Save,
        Step::Check,
    ])
}

enum Step {
    /// A command, as the palette or a shortcut runs it.
    Run(&'static str),
    /// A key pressed and released (with Ctrl or not).
    Press(egui::Key, bool),
    /// Text typed, as the keyboard sends it.
    Type(&'static str),
    /// Frames to wait.
    Wait(u32),
    Save,
    /// Reads the note and logs `selftest ok` or `selftest failed: …`.
    Check,
}

struct SelfTest {
    steps: VecDeque<Step>,
    wait: u32,
    note: PathBuf,
    begun: bool,
}

impl SelfTest {
    fn drive(&mut self, app: &mut App, ctx: &egui::Context, raw: &mut egui::RawInput) {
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
            Step::Type(text) => raw.events.push(egui::Event::Text(text.to_owned())),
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
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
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
        self.app.soft_keyboard_shown(height > 0.0);
        self.app.raw_input(ctx, raw);
        if let Some(test) = self.selftest.as_mut() {
            test.drive(&mut self.app, ctx, raw);
        }
    }
    /// UIKit suspends the app when it leaves the screen: the open note and the workspace are
    /// saved then, straight from the lifecycle.
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.app.save_on_exit();
    }
    fn on_exit(&mut self) {
        self.app.save_on_exit();
    }
}
