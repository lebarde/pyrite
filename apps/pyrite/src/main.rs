//! The desktop app: the UI crate in an eframe window, plus the optional control channel
//! (`--control PORT`) whose requests the window answers on its own thread.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use pyrite_engine::Session;
use pyrite_engine::model::Document;
use pyrite_ui::{App, ControlRequest};
use serde_json::{Value, json};

struct Desktop(App);

impl eframe::App for Desktop {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.0.logic(ctx);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui(ui);
    }
    /// Closing the window never loses work: the open note is saved.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.0.save_now();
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
    session.remember_workspace();
    let mut control = None;
    // Without a vault, a note or the sample named: the last vault opened.
    let mut default_vault = true;
    let mut i = 0;
    while let Some(a) = args.get(i) {
        match a.as_str() {
            "--sample" => {
                session.doc = pyrite_engine::sample::sample_document();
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
    let options = eframe::NativeOptions::default();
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
            Ok(Box::new(Desktop(app)))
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
