//! The window on iOS: a session as on a computer, opened on the app's vault (made the first
//! time in Documents, which Files shows), and the eframe wrapper that hands each frame to
//! `pyrite_ui`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pyrite_engine::chat::{Key, Server};
use pyrite_engine::model::Document;
use pyrite_engine::{FileAccess, Session};
use pyrite_harness_rig::RigAgent;
use pyrite_ui::App;
use serde_json::json;

/// The vault's folder, in the app's Documents folder.
const VAULT: &str = "Pyrite";
/// Its first note, the first time.
const FIRST_NOTE: &str = "Welcome.md";

/// Start the window (it runs until the app ends: iOS ends a process it no longer needs).
pub fn run() {
    let home = pyrite_engine::io::home();
    let documents = home.as_ref().map(|h| h.join("Documents"));
    let session = session(documents.as_deref());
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
            Ok(Box::new(Phone { app }))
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
}

impl eframe::App for Phone {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.app.logic(ctx);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.app.raw_input(ctx, raw_input);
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
