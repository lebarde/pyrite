//! The desktop app: the UI crate in an eframe window, plus the optional control channel
//! (`--control PORT`) whose requests the window answers on its own thread.

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use pyrite_engine::Session;
use pyrite_engine::chat::{Key, Server};
use pyrite_engine::model::Document;
use pyrite_engine::window::{self, WindowState};
use pyrite_harness_rig::RigAgent;
use pyrite_ui::{App, ControlRequest};
use serde_json::{Value, json};

struct Desktop {
    app: App,
    /// Where the window is (read each frame), saved when it closes.
    window: Option<WindowState>,
    /// The state it was left in, asked of the window system again once the window shows.
    reopen: Reopen,
    /// `pyrite://` links handed over by later processes ([`links`]).
    links: Option<mpsc::Receiver<String>>,
}

/// Maximized or full screen as the window was left, asked again once it shows. eframe makes
/// the window hidden until its first frame is painted, and the builder's request reaches the
/// window system before that: on X11 it is a `_NET_WM_STATE` message, which a window manager
/// such as xfwm4 (XFCE) ignores for a window not yet mapped, so the window opened at its
/// normal size (owner's bug, XFCE). The second frame comes after the window is shown.
#[derive(Clone, Copy, Debug, Default)]
struct Reopen {
    maximized: bool,
    fullscreen: bool,
    frames: u32,
}

impl Reopen {
    fn new(saved: Option<&WindowState>) -> Reopen {
        let (maximized, fullscreen) = saved.map_or((false, false), |w| (w.maximized, w.fullscreen));
        Reopen { maximized, fullscreen, frames: 0 }
    }

    /// The commands for this frame (each asked once, on the second frame), and whether another
    /// frame is still needed for them.
    fn commands(&mut self) -> (Vec<egui::ViewportCommand>, bool) {
        if !self.maximized && !self.fullscreen {
            return (Vec::new(), false);
        }
        self.frames = self.frames.saturating_add(1);
        if self.frames < 2 {
            return (Vec::new(), true);
        }
        let mut cmds = Vec::new();
        if self.maximized {
            cmds.push(egui::ViewportCommand::Maximized(true));
        }
        if self.fullscreen {
            cmds.push(egui::ViewportCommand::Fullscreen(true));
        }
        *self = Reopen::default();
        (cmds, false)
    }
}

impl Desktop {
    /// Follow the window: maximized, or its place and size (kept while it is maximized or full
    /// screen, so it comes back to them). The size comes from the drawing area when the window
    /// system gives no rectangle (Wayland never says where a window is).
    fn track(&mut self, ctx: &egui::Context) {
        let (info, area) = ctx.input(|i| (i.viewport().clone(), i.viewport_rect()));
        let size = info.inner_rect.map(|r| r.size()).or(Some(area.size()).filter(|s| s.x > 0.0 && s.y > 0.0));
        let now = window::Observed {
            minimized: info.minimized == Some(true),
            maximized: info.maximized == Some(true),
            fullscreen: info.fullscreen == Some(true),
            inner_size: size.map(|s| (s.x, s.y)),
            outer_pos: info.outer_rect.map(|r| (r.left(), r.top())),
        };
        let next = WindowState::follow(self.window, now);
        if next != self.window {
            pyrite_engine::log::debug(&format!("window: {next:?}"));
        }
        self.window = next;
    }
}

#[cfg(feature = "sound")]
mod film;
#[cfg(unix)]
mod links;
#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]
mod portal;
#[cfg(feature = "sound")]
mod record;
#[cfg(feature = "sound")]
mod sound;

impl eframe::App for Desktop {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Links opened elsewhere on the desktop: here, and the window comes forward.
        while let Some(uri) = self.links.as_ref().and_then(|r| r.try_recv().ok()) {
            self.app.run("uri.handle", json!({"uri": uri}));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        self.app.logic(ctx);
        let (cmds, again) = self.reopen.commands();
        for cmd in cmds {
            ctx.send_viewport_cmd(cmd);
        }
        if again {
            ctx.request_repaint();
        }
        self.track(ctx);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
    }
    /// A see-through window starts from nothing: what Pyrite paints opaque stays so, a
    /// translucent panel lets the desktop show.
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if self.app.session.appearance.translucent_window {
            [0.0; 4]
        } else {
            visuals.panel_fill.to_normalized_gamma_f32()
        }
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.app.raw_input(ctx, raw_input);
    }
    /// Closing the window never loses work: the open note is saved (both versions kept if it
    /// changed outside meanwhile). The window's place is remembered for the next launch.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.app.save_on_exit();
        // The next window is made see-through if the vault wants a translucent one.
        let translucent = self.app.session.appearance.translucent;
        let saved = self.window.and_then(WindowState::checked).map(|w| WindowState { translucent, ..w });
        pyrite_engine::log::debug(&format!("closing; window kept: {saved:?}"));
        if let (Some(file), Some(w)) = (window::file(), saved)
            && let Err(e) = window::write(&file, &w)
        {
            eprintln!("{e}");
        }
    }
}

const USAGE: &str = "\
usage: pyrite [options] [NOTE | FOLDER]...

  FOLDER           open the vault it is in (it, or a parent, holds .pyrite or .obsidian);
                   else open it as a temporary vault, where Pyrite writes nothing but
                   the notes you edit: `pyrite .` for the current folder
  --vault DIR      open DIR as the vault
  --vault-here     open the current folder as the vault
  --no-vault       open no vault (by default: the last vault opened)
  --sample         the sample document
  --control PORT   control channel on 127.0.0.1:PORT
  --install-desktop
                   Linux: add Pyrite to the applications menu with its icon (the icon
                   Wayland desktops show, e.g. GNOME's Alt-Tab), then quit
  --verbose        print diagnostics on standard error: each command (time, result), the
                   window's state (or set PYRITE_VERBOSE=1)
  --completions bash
                   print the Bash completion script
  --version
";

fn main() -> ExitCode {
    pyrite_engine::log::mark_start();
    pyrite_engine::cmd::about::set_build(pyrite_build::ID);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Diagnostics first, so that opening the vault is logged too.
    let verbose = pyrite_engine::log::take_verbose(&mut args) || pyrite_engine::log::verbose_from_env();
    pyrite_engine::log::set_verbose(verbose);
    // Only links: the window already open takes them, as Obsidian's does.
    #[cfg(unix)]
    if links::only_links(&args) && links::hand_over(&args) {
        return ExitCode::SUCCESS;
    }
    let mut session = remembered_session();
    let control = match open_as_asked(&mut session, &args) {
        Ok(control) => control,
        Err(code) => return code,
    };
    if let Some(port) = control {
        session.agents.channel = Some(pyrite_agent::control::channel(port));
    }
    let saved = window::file().and_then(|f| window::read(&f));
    pyrite_engine::log::debug(&format!("window as it was left: {saved:?}"));
    let options = eframe::NativeOptions { viewport: viewport(saved.as_ref(), &mut session), ..Default::default() };
    let result = eframe::run_native(
        "Pyrite",
        options,
        Box::new(move |cc| {
            pyrite_ui::look::install_fonts(&cc.egui_ctx);
            let mut app = App::new(session).fonts_installed();
            app.pick_folder = Some(pick_folder);
            app.pick_file = Some(pick_file);
            #[cfg(feature = "sound")]
            {
                app.player = Some(Box::new(sound::SoundOut::default()));
                app.recorder = Some(Box::new(record::MicIn::default()));
            }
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
            app.clipboard_html = Some(clipboard_html);
            app.copy_html = Some(copy_html);
            app.frameless = true;
            app.own_frame = true;
            let (rgba, side) = pyrite_icon::rgba(256);
            app.default_icon = Some(Arc::new(egui::IconData { rgba, width: side, height: side }));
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
            #[cfg(unix)]
            let links = {
                let ctx = cc.egui_ctx.clone();
                links::listen(move || ctx.request_repaint())
            };
            #[cfg(not(unix))]
            let links = None;
            Ok(Box::new(Desktop { app, window: saved, reopen: Reopen::new(saved.as_ref()), links }))
        }),
    );
    #[cfg(unix)]
    links::forget();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The HTML on the system clipboard, if it has some, within what is converted.
fn clipboard_html() -> Option<String> {
    let html = arboard::Clipboard::new().ok()?.get().html().ok()?;
    (html.len() <= pyrite_engine::html_paste::MAX_HTML_BYTES).then_some(html)
}

thread_local! {
    /// The clipboard written to: on X11 what is copied is served by it, kept for the app's life.
    static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = const { std::cell::RefCell::new(None) };
}

/// A text and its HTML on the system clipboard: a mail pastes the HTML, a text editor the text.
/// Not under Wayland, where arboard writes to X11 only (egui writes the text there).
fn copy_html(text: &str, html: &str) -> bool {
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty()) {
        return false;
    }
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        c.as_mut().is_some_and(|c| c.set().html(html, Some(text)).is_ok())
    })
}

/// A session with what the last ones left: vaults, commands, snapshots, workspace, language
/// (the user's choice, PYRITE_LANG, else the system's), spelling.
fn remembered_session() -> Session {
    let mut session = Session::new(Document::new());
    session.remember_vaults();
    session.remember_commands(None);
    session.keep_snapshots();
    session.remember_workspace();
    session.remember_language(sys_locale::get_locale().as_deref());
    session.remember_spell();
    session.remember_chat();
    session.remember_terminal();
    session
}

/// A bad command line: the error, the usage, and the exit code that goes with them.
fn usage_error(message: &str) -> ExitCode {
    eprintln!("{message}\n\n{}", pyrite_engine::i18n::tr(USAGE));
    ExitCode::from(2)
}

/// Do what the command line says. The answer is the control port asked for; `Err` is the exit
/// code when the window shouldn't open (`--help`, `--version`, a bad option).
fn open_as_asked(session: &mut Session, args: &[String]) -> Result<Option<u16>, ExitCode> {
    let mut control = None;
    let mut links = Vec::new();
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
                        return Err(usage_error(pyrite_engine::i18n::tr("error: --vault needs a folder")));
                    };
                    dir.as_str()
                } else {
                    "."
                };
                if let Err(e) = session.run("vault.open", &json!({"path": dir})) {
                    eprintln!("error: {e}");
                }
                default_vault = false;
            }
            "--no-vault" => default_vault = false,
            "-h" | "--help" => {
                print!("{}", pyrite_engine::i18n::tr(USAGE));
                return Err(ExitCode::SUCCESS);
            }
            "--control" => {
                i += 1;
                match args.get(i).and_then(|p| p.parse::<u16>().ok()).filter(|p| *p > 0) {
                    Some(p) => control = Some(p),
                    None => {
                        eprintln!("error: --control needs a port (1-65535)");
                        return Err(ExitCode::from(2));
                    }
                }
            }
            "--version" => {
                println!("pyrite {}", pyrite_engine::cmd::about::version());
                return Err(ExitCode::SUCCESS);
            }
            "--install-desktop" => return Err(install_desktop()),
            "--completions" => return Err(print_completions(args.get(i + 1).map(String::as_str))),
            link if link.starts_with("pyrite://") => links.push(link.to_string()),
            flag if flag.starts_with("--") => {
                let text = pyrite_engine::i18n::tr("error: unknown option `{name}`");
                return Err(usage_error(&pyrite_engine::i18n::fill(text, &[("name", &flag)])));
            }
            // A folder: the vault it belongs to, else the folder as a temporary vault.
            dir if pyrite_engine::io::is_folder(&session.access, std::path::Path::new(dir)) => {
                if let Err(e) = open_folder(session, dir) {
                    eprintln!("error: {e}");
                }
                default_vault = false;
            }
            path => {
                // Desktops hand files over as `file://` links (the entry's `%U`, for `pyrite://`).
                let local = pyrite_engine::cmd::uri::file_url_path(path);
                if let Err(e) = session.run("file.open", &json!({"path": local.as_deref().unwrap_or(path)})) {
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
    // After the vault: a link's note is in it, unless the link names another.
    for uri in links {
        if let Err(e) = session.run("uri.handle", &json!({"uri": uri})) {
            eprintln!("error: {uri}: {e}");
        }
    }
    Ok(control)
}

/// The window, which opens as it was left: maximized, full screen (noted in the session), or at
/// its place and size. Pyrite's own icon (Alt-Tab, task bar), `assets/pyrite.svg` drawn by
/// `pyrite_icon`; the app id names the window's class for the window manager. No system title
/// bar: Pyrite's own holds the tabs, the side panels' toggles and the window's buttons
/// (`pyrite_ui::titlebar`).
fn viewport(saved: Option<&WindowState>, session: &mut Session) -> egui::ViewportBuilder {
    let (rgba, size) = pyrite_icon::rgba(256);
    let icon = egui::IconData { rgba, width: size, height: size };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Pyrite")
        .with_app_id("pyrite")
        .with_icon(Arc::new(icon))
        .with_decorations(false)
        .with_min_inner_size([window::MIN_SIZE, window::MIN_SIZE]);
    if let Some(w) = saved {
        viewport = viewport.with_inner_size([w.width, w.height]).with_maximized(w.maximized);
        // A translucent window is made see-through when it is created, or never.
        if w.translucent {
            viewport = viewport.with_transparent(true);
            session.appearance.translucent_window = true;
        }
        // Full screen, as it was left (F11 leaves it).
        if w.fullscreen {
            viewport = viewport.with_fullscreen(true);
            session.workspace.fullscreen = true;
        }
        if let (Some(x), Some(y)) = (w.x, w.y) {
            viewport = viewport.with_position([x, y]);
        }
    }
    viewport
}

/// `pyrite DIR`: the vault DIR is in (DIR or one of its parents has `.pyrite/` or
/// `.obsidian/`), else DIR as a temporary vault, where Pyrite writes nothing but the notes.
fn open_folder(session: &mut Session, dir: &str) -> Result<Value, pyrite_engine::CmdError> {
    match pyrite_engine::io::enclosing_vault(&session.access, std::path::Path::new(dir))? {
        Some(vault) => session.run("vault.open", &json!({"path": vault})),
        None => session.run("vault.open", &json!({"path": dir, "temporary": true})),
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

/// `--completions bash`: the script that teaches Bash this command line.
fn print_completions(shell: Option<&str>) -> ExitCode {
    use pyrite_engine::completions::Takes::{Anything, Folder, Nothing, OneOf};
    use pyrite_engine::completions::{Flag, Program};
    if shell != Some("bash") {
        let text = pyrite_engine::i18n::tr("error: unknown option `{name}`");
        return usage_error(&pyrite_engine::i18n::fill(text, &[("name", &shell.unwrap_or("--completions"))]));
    }
    let flags = [
        Flag("--vault", Folder),
        Flag("--vault-here", Nothing),
        Flag("--no-vault", Nothing),
        Flag("--sample", Nothing),
        Flag("--control", Anything),
        Flag("--install-desktop", Nothing),
        Flag("--verbose", Nothing),
        Flag("--completions", OneOf(&["bash"])),
        Flag("--version", Nothing),
        Flag("--help", Nothing),
    ];
    print!("{}", Program { name: "pyrite", flags: &flags, subcommands: &[] }.bash());
    ExitCode::SUCCESS
}

/// `--install-desktop`: the desktop entry and the icon in the user's data folder.
fn install_desktop() -> ExitCode {
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        eprintln!("error: --install-desktop is for Linux desktops (the window carries its icon here)");
        return ExitCode::from(2);
    }
    let (Some(data), Ok(exe)) = (pyrite_engine::desktop::data_dir(), std::env::current_exe()) else {
        eprintln!("error: no data folder (set HOME or XDG_DATA_HOME) or no program path");
        return ExitCode::FAILURE;
    };
    match pyrite_engine::desktop::install(&data, &exe) {
        Ok(files) => {
            for f in files {
                println!("wrote {}", f.display());
            }
            refresh_icon_cache(&data);
            println!("Pyrite is in the applications menu; restart it to see its icon.");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Another program's icon cache in the user's theme hides the new icon (GNOME trusts it): rebuild
/// it with `gtk-update-icon-cache`, else remove it (GTK then reads the folders).
fn refresh_icon_cache(data: &std::path::Path) {
    use pyrite_engine::desktop;
    let Some(cache) = desktop::icon_cache(data) else { return };
    let rebuilt = std::process::Command::new("gtk-update-icon-cache")
        .args(["-q", "-f", "-t"])
        .arg(desktop::icon_theme(data))
        .status()
        .is_ok_and(|s| s.success());
    if rebuilt {
        println!("rebuilt {}", cache.display());
    } else {
        match pyrite_engine::io::delete_file(&pyrite_engine::FileAccess::Unrestricted, &cache) {
            Ok(()) => println!("removed the stale {}", cache.display()),
            Err(e) => eprintln!("warning: {} hides the icon and can't be removed: {e}", cache.display()),
        }
    }
}

/// The system's file dialog, as [`pick_folder`]'s, for a file from outside the vault.
fn pick_file(start: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    #[cfg(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    match portal::pick_file("Open a file", start) {
        Ok(chosen) => return chosen,
        Err(e) => pyrite_engine::log::debug(&format!("file dialog: no desktop portal ({e}), trying rfd")),
    }
    let mut dialog = rfd::FileDialog::new().set_title("Open a file");
    if let Some(dir) = start {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_file()
}

/// The system's folder dialog (the XDG desktop portal on Linux and the BSDs, the native one
/// on macOS and Windows), for the vault picker. It runs on its own thread.
fn pick_folder(start: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    #[cfg(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    match portal::pick_folder("Open folder as vault", start) {
        Ok(chosen) => return chosen,
        Err(e) => pyrite_engine::log::debug(&format!("folder dialog: no desktop portal ({e}), trying rfd")),
    }
    let mut dialog = rfd::FileDialog::new().set_title("Open folder as vault");
    if let Some(dir) = start {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_folder()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Owner's bug (XFCE): a window left maximized opened at its normal size, xfwm4 ignoring
    /// the request made while the window was still hidden. It is asked again on the second
    /// frame, once, after the window is shown.
    #[test]
    fn a_window_left_maximized_is_maximized_again_once_shown() {
        let left = WindowState { maximized: true, width: 800.0, height: 600.0, ..WindowState::default() };
        let mut reopen = Reopen::new(Some(&left));
        assert_eq!(reopen.commands(), (Vec::new(), true), "first frame: still hidden");
        assert_eq!(reopen.commands(), (vec![egui::ViewportCommand::Maximized(true)], false));
        assert_eq!(reopen.commands(), (Vec::new(), false), "asked once");
        // Full screen too; a window left at its size, or no file, asks nothing.
        let full = WindowState { fullscreen: true, ..left };
        let mut reopen = Reopen::new(Some(&full));
        reopen.commands();
        let (cmds, _) = reopen.commands();
        assert!(cmds.contains(&egui::ViewportCommand::Fullscreen(true)));
        let normal = WindowState { maximized: false, ..left };
        assert_eq!(Reopen::new(Some(&normal)).commands(), (Vec::new(), false));
        assert_eq!(Reopen::new(None).commands(), (Vec::new(), false));
    }
}
