//! Pyrite in a browser: the same window, on a canvas. Its vault lives in the browser
//! (`engine::memfs`), kept in the page's local storage, a few megabytes at most: a note that
//! doesn't fit there fails to save, and says so. It needs no server but the one serving its files.

#[cfg(target_arch = "wasm32")]
mod web {
    use std::io::{Error, Result};
    use std::path::{Path, PathBuf};

    use eframe::wasm_bindgen::JsCast;
    use pyrite_engine::Session;
    use pyrite_engine::memfs::{self, Change};
    use pyrite_engine::model::Document;
    use pyrite_ui::App;
    use serde_json::json;
    use web_sys::{HtmlCanvasElement, Storage};

    /// Where the vault is in the memory file system.
    const VAULT: &str = "/vault";
    /// Prefixes of the local storage's keys: a file as text, a file as hexadecimal, a folder.
    const TEXT: &str = "pyrite-file:";
    const BINARY: &str = "pyrite-binary:";
    const FOLDER: &str = "pyrite-folder:";

    fn storage() -> Option<Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn unhex(text: &str) -> Vec<u8> {
        let digit = |c: u8| char::from(c).to_digit(16).and_then(|d| u8::try_from(d).ok());
        text.as_bytes()
            .chunks_exact(2)
            .filter_map(|pair| Some(digit(*pair.first()?)? * 16 + digit(*pair.get(1)?)?))
            .collect()
    }

    /// Keep a change of the vault in the local storage.
    fn keep(change: Change<'_>) -> Result<()> {
        let refused = |what: &Path| Error::other(format!("{}: the browser's storage refused it", what.display()));
        let s = storage().ok_or_else(|| Error::other("this browser gives no storage"))?;
        match change {
            Change::File(p, bytes) => {
                let key = p.to_string_lossy();
                let _ = s.remove_item(&format!("{TEXT}{key}"));
                let _ = s.remove_item(&format!("{BINARY}{key}"));
                let done = match std::str::from_utf8(bytes) {
                    Ok(text) => s.set_item(&format!("{TEXT}{key}"), text),
                    Err(_) => s.set_item(&format!("{BINARY}{key}"), &hex(bytes)),
                };
                done.map_err(|_| refused(p))
            }
            Change::Folder(p) => s.set_item(&format!("{FOLDER}{}", p.to_string_lossy()), "").map_err(|_| refused(p)),
            Change::Removed(p) => {
                for prefix in [TEXT, BINARY, FOLDER] {
                    let _ = s.remove_item(&format!("{prefix}{}", p.to_string_lossy()));
                }
                Ok(())
            }
        }
    }

    /// Put back what the local storage holds.
    fn restore() {
        let Some(s) = storage() else { return };
        let count = s.length().unwrap_or(0);
        let keys: Vec<String> = (0..count).filter_map(|i| s.key(i).ok().flatten()).collect();
        for key in keys {
            let value = s.get_item(&key).ok().flatten().unwrap_or_default();
            if let Some(p) = key.strip_prefix(TEXT) {
                memfs::restore_file(&PathBuf::from(p), value.into_bytes());
            } else if let Some(p) = key.strip_prefix(BINARY) {
                memfs::restore_file(&PathBuf::from(p), unhex(&value));
            } else if let Some(p) = key.strip_prefix(FOLDER) {
                memfs::restore_folder(Path::new(p));
            }
        }
    }

    /// The vault of the browser, made with a first note the first time.
    fn session() -> Session {
        restore();
        memfs::set_store(keep);
        let vault = Path::new(VAULT);
        if !memfs::exists(vault) {
            let made = memfs::create_dir_all(vault).and_then(|()| {
                memfs::write(vault.join("Welcome.md"), pyrite_engine::sample::sample_document().plain_text())
            });
            if let Err(e) = made {
                pyrite_engine::log::debug(&format!("the first note: {e}"));
            }
        }
        let mut session = Session::new(Document::new());
        let language = web_sys::window().and_then(|w| w.navigator().language());
        session.remember_language(language.as_deref());
        if let Err(e) = session.run("vault.open", &json!({"path": VAULT})) {
            session.status = e.to_string();
        }
        // The window opens on a note, not on nothing.
        if session.tab_is_empty() {
            let _ = session.run("file.open", &json!({"path": "Welcome.md"}));
        }
        session
    }

    struct Web {
        app: App,
    }

    impl eframe::App for Web {
        fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            self.app.logic(ctx);
        }
        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            self.app.ui(ui);
        }
        fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
            self.app.raw_input(ctx, raw_input);
        }
    }

    pub async fn start() {
        pyrite_engine::cmd::about::set_build(pyrite_build::ID);
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("pyrite"))
            .and_then(|e| e.dyn_into::<HtmlCanvasElement>().ok());
        let Some(canvas) = canvas else { return };
        let options = eframe::WebOptions::default();
        let runner = eframe::WebRunner::new();
        let started = runner.start(
            canvas,
            options,
            Box::new(|cc| {
                pyrite_ui::look::install_fonts(&cc.egui_ctx);
                Ok(Box::new(Web { app: App::new(session()).fonts_installed() }))
            }),
        );
        if let Err(e) = started.await {
            pyrite_engine::log::debug(&format!("couldn't start: {e:?}"));
        }
    }
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(web::start());
}
