//! The desktop app: the UI crate in an eframe window, plus the optional control channel
//! (`--control PORT`) whose requests the window answers on its own thread.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use pyrite_engine::Session;
use pyrite_engine::model::Document;
use pyrite_engine::window::{self, WindowState};
use pyrite_ui::{App, ControlRequest};
use serde_json::{Value, json};

struct Desktop {
    app: App,
    /// Where the window is (read each frame), saved when it closes.
    window: Option<WindowState>,
}

impl Desktop {
    /// Follow the window: maximized, or its place and size (kept while it is maximized or full
    /// screen, so it comes back to them).
    fn track(&mut self, ctx: &egui::Context) {
        let info = ctx.input(|i| i.viewport().clone());
        if info.minimized == Some(true) {
            return;
        }
        let mut w = self.window.unwrap_or_default();
        w.fullscreen = info.fullscreen == Some(true);
        if w.fullscreen {
            // Its place and size are kept for when it leaves full screen.
            self.window = Some(w).filter(|w| w.width > 0.0).or(self.window);
            return;
        }
        w.maximized = info.maximized == Some(true);
        if !w.maximized {
            if let Some(r) = info.inner_rect {
                w.width = r.width();
                w.height = r.height();
            }
            if let Some(r) = info.outer_rect {
                w.x = Some(r.left());
                w.y = Some(r.top());
            }
        }
        if w.width > 0.0 {
            self.window = Some(w);
        }
    }
}

impl eframe::App for Desktop {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.app.logic(ctx);
        self.track(ctx);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
    }
    /// Closing the window never loses work: the open note is saved (both versions kept if it
    /// changed outside meanwhile). The window's place is remembered for the next launch.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.app.save_on_exit();
        if let (Some(file), Some(w)) = (window::file(), self.window.and_then(WindowState::checked))
            && let Err(e) = window::write(&file, &w)
        {
            eprintln!("{e}");
        }
    }
}

const USAGE: &str = "\
usage: pyrite [options] [NOTE]...

  --vault DIR      open DIR as the vault
  --vault-here     open the current folder as the vault
  --no-vault       open no vault (by default: the last vault opened)
  --sample         the sample document
  --control PORT   control channel on 127.0.0.1:PORT
  --version
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut session = Session::new(Document::new());
    session.remember_vaults();
    session.keep_snapshots();
    session.remember_workspace();
    let mut control = None;
    // Without a vault, a note or the sample named: the last vault opened.
    let mut default_vault = true;
    let mut i = 0;
    while let Some(a) = args.get(i) {
        match a.as_str() {
            "--sample" => {
                session.tab.doc = pyrite_engine::sample::sample_document();
                default_vault = false;
            }
            "--vault" | "--vault-here" => {
                let dir = if a == "--vault" {
                    i += 1;
                    let Some(dir) = args.get(i) else {
                        eprintln!("error: --vault needs a folder\n\n{USAGE}");
                        return ExitCode::from(2);
                    };
                    dir.clone()
                } else {
                    ".".to_string()
                };
                if let Err(e) = session.run("vault.open", &json!({"path": dir})) {
                    eprintln!("error: {e}");
                }
                default_vault = false;
            }
            "--no-vault" => default_vault = false,
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--control" => {
                i += 1;
                match args.get(i).and_then(|p| p.parse::<u16>().ok()).filter(|p| *p > 0) {
                    Some(p) => control = Some(p),
                    None => {
                        eprintln!("error: --control needs a port (1-65535)");
                        return ExitCode::from(2);
                    }
                }
            }
            "--version" => {
                println!("pyrite {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            flag if flag.starts_with("--") => {
                eprintln!("error: unknown option `{flag}`\n\n{USAGE}");
                return ExitCode::from(2);
            }
            path => {
                if let Err(e) = session.run("file.open", &json!({"path": path})) {
                    eprintln!("error: {e}");
                }
                default_vault = false;
            }
        }
        i += 1;
    }
    if default_vault {
        match session.run("vault.openLast", &json!({})) {
            Ok(_) | Err(pyrite_engine::CmdError::Disabled(_)) => {}
            Err(e) => eprintln!("error: the last vault: {e}"),
        }
    }
    // The window opens as it was left: maximized, or at its place and size.
    // Pyrite's own icon (Alt-Tab, task bar), drawn in code; the app id names the window's
    // class for the window manager.
    let (rgba, size) = pyrite_ui::app_icon::rgba(256);
    let icon = egui::IconData { rgba, width: size, height: size };
    let mut viewport =
        egui::ViewportBuilder::default().with_title("Pyrite").with_app_id("pyrite").with_icon(Arc::new(icon));
    if let Some(port) = control {
        session.agents.channel = Some(pyrite_engine::agents::Channel {
            kind: "control".into(),
            port: Some(port),
            key_file: pyrite_agent::control::key_path(port).map(|p| p.display().to_string()),
        });
    }
    let saved = window::file().and_then(|f| window::read(&f));
    if let Some(w) = saved {
        viewport = viewport.with_inner_size([w.width, w.height]).with_maximized(w.maximized);
        // Full screen, as it was left (F11 leaves it).
        if w.fullscreen {
            viewport = viewport.with_fullscreen(true);
            session.workspace.fullscreen = true;
        }
        if let (Some(x), Some(y)) = (w.x, w.y) {
            viewport = viewport.with_position([x, y]);
        }
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let result = eframe::run_native(
        "Pyrite",
        options,
        Box::new(move |cc| {
            pyrite_ui::look::install_fonts(&cc.egui_ctx);
            let mut app = App::new(session).fonts_installed();
            if let Some(port) = control {
                let (tx, rx) = mpsc::channel::<ControlRequest>();
                app = app.with_control(rx, pyrite_agent::protocol::handle);
                let handler = window_handler(tx, cc.egui_ctx.clone());
                std::thread::spawn(move || {
                    if let Err(e) = pyrite_agent::control::serve(handler, port) {
                        eprintln!("control: {e}");
                    }
                });
            }
            Ok(Box::new(Desktop { app, window: saved }))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Forward each request to the UI thread and wait for its answer (the window may be busy).
fn window_handler(tx: Sender<ControlRequest>, ctx: egui::Context) -> pyrite_agent::control::Handler {
    Arc::new(move |req: &Value| {
        let (reply, answer) = mpsc::channel();
        if tx.send(ControlRequest { request: req.clone(), reply }).is_err() {
            return json!({"ok": false, "error": "the window is closed"});
        }
        ctx.request_repaint();
        answer
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|_| json!({"ok": false, "error": "the window didn't answer"}))
    })
}
