//! A terminal: a program (a shell) running in a pseudo-terminal, and the screen it writes.
//!
//! [`Terminal::spawn`] starts the program; a thread of its own reads what the program writes and
//! keeps the screen ([`alacritty_terminal`] emulates xterm: colours, the alternate screen, the
//! mouse, bracketed paste, the scrollback) and calls the window's [`Wake`] when there is
//! something new to paint, so that a window repaints only then — and only for the tab it draws
//! ([`Terminal::set_shown`]). The window reads the view with
//! [`Terminal::screen`] and sends keys, text, pastes, the mouse and its size. Nothing here knows
//! a toolkit, nor Pyrite: the engine keeps a terminal in a tab, the window draws it.
//!
//! Not for the web (a page can't start a process): the crate is empty on wasm32.

#![cfg(not(target_arch = "wasm32"))]

pub mod glyphs;
pub mod input;
#[cfg(unix)]
mod last_words;
mod palette;
mod screen;
pub mod shell;

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{self, CursorShape, CursorStyle};

pub use input::{Button, Key, Mods, MouseAction};
pub use palette::{Palette, Rgb};
pub use screen::{Cursor, Look, Run, Screen, Shape};

/// Called from the terminal's thread when there is something new to paint (or the program
/// ended, or rang the bell): the window asks for a frame.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// The most lines a terminal keeps above its view.
pub const MAX_SCROLLBACK: usize = 100_000;
/// The largest view, in cells: a window's size is input like any other.
pub const MAX_COLS: u16 = 1000;
/// The most lines of a view, as [`MAX_COLS`].
pub const MAX_LINES: u16 = 500;
/// The smallest view: the emulation needs a cell to stand on.
const MIN_CELLS: u16 = 2;

/// The view's size, in cells, and a cell's in pixels (programs that draw pictures ask for it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    /// Cells across.
    pub cols: u16,
    /// Cells down.
    pub lines: u16,
    /// A cell's width, in pixels.
    pub cell_width: u16,
    /// A cell's height, in pixels.
    pub cell_height: u16,
}

impl Size {
    /// A view of `cols` × `lines` cells, kept within [`MAX_COLS`] and [`MAX_LINES`].
    pub fn new(cols: u16, lines: u16, cell_width: u16, cell_height: u16) -> Size {
        Size {
            cols: cols.clamp(MIN_CELLS, MAX_COLS),
            lines: lines.clamp(MIN_CELLS, MAX_LINES),
            cell_width: cell_width.max(1),
            cell_height: cell_height.max(1),
        }
    }

    fn window(self) -> WindowSize {
        WindowSize {
            num_lines: self.lines,
            num_cols: self.cols,
            cell_width: self.cell_width,
            cell_height: self.cell_height,
        }
    }
}

impl Default for Size {
    /// A classic terminal's 80 × 24, until the window says how much room it has.
    fn default() -> Size {
        Size::new(80, 24, 8, 16)
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        usize::from(self.lines)
    }
    fn screen_lines(&self) -> usize {
        usize::from(self.lines)
    }
    fn columns(&self) -> usize {
        usize::from(self.cols)
    }
}

/// The cursor a program gets until it asks for another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorChoice {
    /// Its shape.
    pub shape: CursorKind,
    /// Whether it blinks.
    pub blinking: bool,
}

/// The cursor's shapes a user may choose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorKind {
    /// Fills the cell.
    #[default]
    Block,
    /// A bar before the character, as in the editor.
    Bar,
    /// A line under the character.
    Underline,
}

/// What to run, where, and how the terminal keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The program; `None`: the system's own shell ([`shell::default_program`]).
    pub program: Option<String>,
    /// What the program is started with.
    pub args: Vec<String>,
    /// The folder it starts in (the program's own, `$HOME` for a shell, when `None`).
    pub cwd: Option<PathBuf>,
    /// Variables added to the environment Pyrite runs in.
    pub env: Vec<(String, String)>,
    /// Lines kept above the view (at most [`MAX_SCROLLBACK`]).
    pub scrollback: usize,
    /// The cursor until the program asks for another.
    pub cursor: CursorChoice,
}

impl Options {
    fn config(&self) -> Config {
        let shape = match self.cursor.shape {
            CursorKind::Block => CursorShape::Block,
            CursorKind::Bar => CursorShape::Beam,
            CursorKind::Underline => CursorShape::Underline,
        };
        Config {
            scrolling_history: self.scrollback.min(MAX_SCROLLBACK),
            default_cursor_style: CursorStyle { shape, blinking: self.cursor.blinking },
            ..Config::default()
        }
    }
}

/// How a selection grows from where it began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectKind {
    /// Cell by cell (a drag).
    Cells,
    /// Word by word (a double click).
    Words,
    /// Line by line (a triple click).
    Lines,
}

/// What the terminal's thread tells the rest, and what it answers the program with.
struct Shared {
    alive: AtomicBool,
    exit_code: Mutex<Option<i32>>,
    title: Mutex<Option<String>>,
    bell: AtomicBool,
    /// Text the program asked to copy (OSC 52), for the window to put on the clipboard.
    clipboard: Mutex<Option<String>>,
    palette: Mutex<Palette>,
    size: Mutex<Size>,
    /// The way to the program, once its thread runs (the answers to its questions go there).
    sender: OnceLock<EventLoopSender>,
    wake: Mutex<Option<Wake>>,
    /// Whether the window draws this terminal's tab now (see [`Terminal::set_shown`]).
    shown: AtomicBool,
    /// The program wrote while the tab was hidden: the window owes that screen one frame, paid
    /// when the tab is drawn again.
    missed: AtomicBool,
}

/// A lock that a panic elsewhere didn't spoil: what it guards is plain data, still whole.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// Ask the window for a frame — while it draws this terminal's tab. Hidden, its tab is not
    /// painted: the frame would paint nothing, so the output is remembered and paid back as one
    /// frame when [`Terminal::set_shown`] brings the tab back.
    fn wake(&self) {
        if !self.shown.load(Ordering::Acquire) {
            self.missed.store(true, Ordering::Release);
            // The tab may have been shown between the load and the store: `set_shown` then found
            // nothing missed, and this output would wait for the next one. Whoever takes the
            // flag back pays the frame, once.
            if !self.shown.load(Ordering::Acquire) || !self.missed.swap(false, Ordering::AcqRel) {
                return;
            }
        }
        if let Some(wake) = lock(&self.wake).as_ref() {
            wake();
        }
    }

    fn send(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if let Some(sender) = self.sender.get() {
            // The program may have ended: nothing reads any more, and that is fine.
            let _ = sender.send(Msg::Input(Cow::Owned(bytes)));
        }
    }
}

/// Hears the emulation's events, on the terminal's thread.
#[derive(Clone)]
struct Listener(Arc<Shared>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let shared = &self.0;
        match event {
            Event::Wakeup | Event::CursorBlinkingChange | Event::MouseCursorDirty => shared.wake(),
            Event::Title(title) => *lock(&shared.title) = Some(title),
            Event::ResetTitle => *lock(&shared.title) = None,
            Event::Bell => {
                shared.bell.store(true, Ordering::Release);
                shared.wake();
            }
            Event::ClipboardStore(_, text) => {
                *lock(&shared.clipboard) = Some(text);
                shared.wake();
            }
            // A program may not read the clipboard (OSC 52's paste is off): nothing to answer.
            Event::ClipboardLoad(..) => {}
            Event::ColorRequest(index, answer) => {
                let palette = *lock(&shared.palette);
                let [r, g, b] = match index {
                    256 => palette.foreground,
                    257 => palette.background,
                    258 => palette.cursor,
                    i => palette.indexed(u8::try_from(i).unwrap_or(15)),
                };
                shared.send(answer(ansi::Rgb { r, g, b }).into_bytes());
            }
            Event::TextAreaSizeRequest(answer) => {
                let size = *lock(&shared.size);
                shared.send(answer(size.window()).into_bytes());
            }
            Event::PtyWrite(text) => shared.send(text.into_bytes()),
            // Told before the program's last words are read: the terminal ends with `Exit`, once they are on the
            // screen.
            Event::ChildExit(status) => *lock(&shared.exit_code) = status.code(),
            Event::Exit => {
                shared.alive.store(false, Ordering::Release);
                shared.wake();
            }
        }
    }
}

/// The program's side: the way to its thread, and (on Unix) what tells whether it runs another
/// program in the foreground.
struct Process {
    sender: EventLoopSender,
    #[cfg(unix)]
    leader: Leader,
}

/// The shell, and the PTY whose foreground process group says who has the keyboard.
#[cfg(unix)]
struct Leader {
    master: std::fs::File,
    shell: u32,
}

/// A terminal and its program.
pub struct Terminal {
    term: Arc<FairMutex<Term<Listener>>>,
    shared: Arc<Shared>,
    /// `None`: a terminal fed by hand ([`Terminal::offline`]).
    process: Option<Process>,
    /// Reads what [`Terminal::feed`] gives a terminal without a program.
    parser: Mutex<ansi::Processor>,
    /// The program's name, for a tab without a title.
    name: String,
    focused: AtomicBool,
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal").field("name", &self.name).field("alive", &self.alive()).finish_non_exhaustive()
    }
}

impl Terminal {
    /// Start `options`' program in a terminal of `size`; `wake` is called when there is
    /// something new to paint. The error says why it couldn't start, as the system put it.
    pub fn spawn(options: &Options, size: Size, wake: Wake) -> Result<Terminal, String> {
        let (mut terminal, listener) = Terminal::new(options, size, Some(wake));
        let (pty, program) = open_pty(options, size).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        let leader = Leader { master: pty.file().try_clone().map_err(|e| e.to_string())?, shell: pty.child().id() };
        #[cfg(unix)]
        let pty = last_words::LastWords(pty);
        let event_loop =
            EventLoop::new(Arc::clone(&terminal.term), listener, pty, true, false).map_err(|e| e.to_string())?;
        let sender = event_loop.channel();
        let _ = terminal.shared.sender.set(sender.clone());
        terminal.shared.alive.store(true, Ordering::Release);
        // The thread ends when the program does, or when this terminal is dropped (`Shutdown`):
        // it then closes the PTY, which hangs the program up. Nobody waits for it.
        drop(event_loop.spawn());
        terminal.process = Some(Process {
            sender,
            #[cfg(unix)]
            leader,
        });
        terminal.name = shell::program_name(&program.unwrap_or_else(shell::default_name));
        Ok(terminal)
    }

    /// A terminal with no program, its screen written with [`Terminal::feed`]: for tests, the
    /// benchmarks, and a window's preview.
    pub fn offline(options: &Options, size: Size) -> Terminal {
        Terminal::new(options, size, None).0
    }

    fn new(options: &Options, size: Size, wake: Option<Wake>) -> (Terminal, Listener) {
        let shared = Arc::new(Shared {
            alive: AtomicBool::new(false),
            exit_code: Mutex::new(None),
            title: Mutex::new(None),
            bell: AtomicBool::new(false),
            clipboard: Mutex::new(None),
            palette: Mutex::new(Palette::default()),
            size: Mutex::new(size),
            sender: OnceLock::new(),
            wake: Mutex::new(wake),
            shown: AtomicBool::new(true),
            missed: AtomicBool::new(false),
        });
        let listener = Listener(Arc::clone(&shared));
        let term = Term::new(options.config(), &size, listener.clone());
        let name = options.program.as_deref().map(shell::program_name).unwrap_or_default();
        let terminal = Terminal {
            term: Arc::new(FairMutex::new(term)),
            shared,
            process: None,
            parser: Mutex::new(ansi::Processor::new()),
            name,
            focused: AtomicBool::new(true),
        };
        (terminal, listener)
    }

    /// Write `bytes` as if the program had: what a terminal without a program shows.
    pub fn feed(&self, bytes: &[u8]) {
        let mut term = self.term.lock();
        lock(&self.parser).advance(&mut *term, bytes);
    }

    /// Who to call when there is something new to paint.
    pub fn set_wake(&self, wake: Wake) {
        *lock(&self.shared.wake) = Some(wake);
    }

    /// Whether the window draws this terminal's tab now. A program writing in a tab nobody sees
    /// has nothing to paint: while `shown` is false its output asks for no frame, so a
    /// background `cargo build` or `tail -f` leaves the window asleep. What arrived meanwhile is
    /// one screen the window has still to show: coming back to `true` pays for it with a single
    /// frame, which reads the screen whole.
    pub fn set_shown(&self, shown: bool) {
        let was_hidden = !self.shared.shown.swap(shown, Ordering::AcqRel);
        if shown && was_hidden && self.shared.missed.swap(false, Ordering::AcqRel) {
            self.shared.wake();
        }
    }

    /// Whether the window draws this terminal's tab now ([`Terminal::set_shown`]).
    pub fn shown(&self) -> bool {
        self.shared.shown.load(Ordering::Acquire)
    }

    /// The colours to paint with.
    pub fn set_palette(&self, palette: Palette) {
        *lock(&self.shared.palette) = palette;
    }

    /// The scrollback's length and the cursor's default shape, changed.
    pub fn set_options(&self, options: &Options) {
        self.term.lock().set_options(options.config());
    }

    /// Send what a key sends; whether it sends anything.
    pub fn key(&self, key: Key, mods: Mods) -> bool {
        let app_cursor = self.term.lock().mode().contains(TermMode::APP_CURSOR);
        match input::key_bytes(key, mods, app_cursor) {
            Some(bytes) => {
                self.input(bytes);
                true
            }
            None => false,
        }
    }

    /// Send typed text; with `alt` (Meta), after an Escape.
    pub fn text(&self, text: &str, alt: bool) {
        if let Some(bytes) = input::alt_text(text, alt) {
            self.input(bytes);
        }
    }

    /// Send pasted text: bracketed when the program asked (a shell then doesn't run it at once).
    pub fn paste(&self, text: &str) {
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        self.input(input::paste_bytes(text, bracketed));
    }

    /// What the user sends goes to the program, and the view goes back to the bottom, where
    /// the program writes, its selection let go.
    fn input(&self, bytes: Vec<u8>) {
        {
            let mut term = self.term.lock();
            if term.grid().display_offset() != 0 {
                term.scroll_display(Scroll::Bottom);
            }
            term.selection = None;
        }
        self.shared.send(bytes);
    }

    /// The window has (or lost) the keyboard: the cursor is solid (or hollow), and a program
    /// that asked to know (focus reporting: `vim`) is told.
    pub fn set_focused(&self, focused: bool) {
        if self.focused.swap(focused, Ordering::AcqRel) == focused {
            return;
        }
        let mut term = self.term.lock();
        term.is_focused = focused;
        let report = term.mode().contains(TermMode::FOCUS_IN_OUT);
        drop(term);
        if report {
            self.shared.send(if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
        }
    }

    /// The view is now `size`: the screen is laid out again and the program told (it gets
    /// `SIGWINCH` on Unix).
    pub fn resize(&self, size: Size) {
        {
            let mut current = lock(&self.shared.size);
            if *current == size {
                return;
            }
            *current = size;
        }
        self.term.lock().resize(size);
        if let Some(p) = &self.process {
            let _ = p.sender.send(Msg::Resize(size.window()));
        }
    }

    /// The view's size.
    pub fn size(&self) -> Size {
        *lock(&self.shared.size)
    }

    /// What the view shows now.
    pub fn screen(&self) -> Screen {
        let palette = *lock(&self.shared.palette);
        let focused = self.focused.load(Ordering::Acquire);
        screen::read(&self.term.lock(), &palette, focused)
    }

    /// Scroll the view `lines` up into the history (down when negative).
    pub fn scroll(&self, lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(lines));
    }

    /// The program shows its alternate screen (a full-screen program: `less`, `htop`, `vim`),
    /// which has no history: the wheel then sends it arrows.
    pub fn alternate_screen(&self) -> bool {
        let mode = *self.term.lock().mode();
        mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL)
    }

    /// The program asked for the mouse: clicks and the wheel go to it.
    pub fn wants_mouse(&self) -> bool {
        self.term.lock().mode().intersects(TermMode::MOUSE_MODE)
    }

    /// Tell a program that asked for the mouse what it did at `line`, `col` of the view;
    /// whether it was told (a motion it didn't ask for isn't).
    pub fn mouse(&self, button: Button, action: MouseAction, line: usize, col: usize, mods: Mods) -> bool {
        let mode = *self.term.lock().mode();
        let wanted = match action {
            MouseAction::Motion if button == Button::None => mode.contains(TermMode::MOUSE_MOTION),
            MouseAction::Motion => mode.intersects(TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG),
            _ => mode.intersects(TermMode::MOUSE_MODE),
        };
        if !wanted {
            return false;
        }
        let sgr = mode.contains(TermMode::SGR_MOUSE);
        self.shared.send(input::mouse_bytes(button, action, line, col, mods, sgr));
        true
    }

    /// Begin a selection at `line`, `col` of the view (`right`: in the cell's right half).
    pub fn select(&self, kind: SelectKind, line: usize, col: usize, right: bool) {
        let mut term = self.term.lock();
        let point = view_point(&term, line, col);
        let ty = match kind {
            SelectKind::Cells => SelectionType::Simple,
            SelectKind::Words => SelectionType::Semantic,
            SelectKind::Lines => SelectionType::Lines,
        };
        term.selection = Some(Selection::new(ty, point, side(right)));
    }

    /// Carry the selection to `line`, `col` of the view.
    pub fn extend_selection(&self, line: usize, col: usize, right: bool) {
        let mut term = self.term.lock();
        let point = view_point(&term, line, col);
        if let Some(s) = term.selection.as_mut() {
            s.update(point, side(right));
        }
    }

    /// Select nothing.
    pub fn clear_selection(&self) {
        self.term.lock().selection = None;
    }

    /// The selected text, if any is selected.
    pub fn selected_text(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|t| !t.is_empty())
    }

    /// The title the program gave the terminal, if it gave one.
    pub fn title(&self) -> Option<String> {
        lock(&self.shared.title).clone().filter(|t| !t.trim().is_empty())
    }

    /// The program's name (`bash`, `pwsh`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the bell rang since this was last asked.
    pub fn take_bell(&self) -> bool {
        self.shared.bell.swap(false, Ordering::AcqRel)
    }

    /// Text the program asked to copy since this was last asked.
    pub fn take_clipboard(&self) -> Option<String> {
        lock(&self.shared.clipboard).take()
    }

    /// Whether its program still runs.
    pub fn alive(&self) -> bool {
        self.shared.alive.load(Ordering::Acquire)
    }

    /// The program's exit code, once it ended (none if a signal ended it).
    pub fn exit_code(&self) -> Option<i32> {
        *lock(&self.shared.exit_code)
    }

    /// Whether the shell runs another program in the foreground (`vim`, a build): the PTY's
    /// foreground process group is not the shell's. Unknown on Windows: false.
    pub fn runs_a_program(&self) -> bool {
        if !self.alive() {
            return false;
        }
        #[cfg(unix)]
        if let Some(p) = &self.process
            && let Ok(group) = rustix::termios::tcgetpgrp(&p.leader.master)
        {
            return u32::try_from(group.as_raw_nonzero().get()).ok() != Some(p.leader.shell);
        }
        false
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // The thread closes the PTY (the program is hung up) and ends; nobody waits for it.
        if let Some(p) = &self.process {
            let _ = p.sender.send(Msg::Shutdown);
        }
    }
}

/// The point of the grid at `line`, `col` of the view (the view may be scrolled back).
fn view_point<T>(term: &Term<T>, line: usize, col: usize) -> Point {
    let lines = term.screen_lines().saturating_sub(1);
    let cols = term.columns().saturating_sub(1);
    let offset = i32::try_from(term.grid().display_offset()).unwrap_or(0);
    let line = i32::try_from(line.min(lines)).unwrap_or(0);
    Point::new(Line(line - offset), Column(col.min(cols)))
}

fn side(right: bool) -> Side {
    if right { Side::Right } else { Side::Left }
}

/// Open the PTY with `options`' program (or the system's shell), and say which program it runs
/// (`None`: the user's shell, which the system names). On Windows without a program named, the
/// first of [`shell::WINDOWS_SHELLS`] that starts.
///
/// One at a time: outside Linux, the C library's `openpty` finds the terminal's other end by `ptsname`,
/// which answers in a buffer all threads share. Two terminals opened at the same instant could get each
/// other's, and a program would not start (seen on FreeBSD:
/// `terminals_opened_at_the_same_time_all_start`).
///
/// Known, on FreeBSD: a program that ends while the library still holds its end of the terminal, about a
/// millisecond after it starts, shows nothing: the system throws away what it wrote (tried apart from
/// Pyrite: all of 60). A shell, which stays, is never one.
fn open_pty(options: &Options, size: Size) -> std::io::Result<(tty::Pty, Option<String>)> {
    static OPENING: Mutex<()> = Mutex::new(());
    let _alone = lock(&OPENING);
    let tried: Vec<(String, Vec<String>)> = match (&options.program, shell::default_program()) {
        (Some(program), _) => vec![(program.clone(), options.args.clone())],
        (None, Some(_)) if cfg!(windows) => {
            shell::WINDOWS_SHELLS.iter().map(|p| (p.to_string(), options.args.clone())).collect()
        }
        (None, Some((program, args))) => {
            vec![(program, if options.args.is_empty() { args } else { options.args.clone() })]
        }
        (None, None) => Vec::new(),
    };
    let mut env: std::collections::HashMap<String, String> = options.env.iter().cloned().collect();
    // What a program reads to know what the terminal can do: xterm's keys and 256 colours, and
    // 24-bit colour. The user's own variables win.
    env.entry("TERM".into()).or_insert_with(|| "xterm-256color".into());
    env.entry("COLORTERM".into()).or_insert_with(|| "truecolor".into());
    env.entry("TERM_PROGRAM".into()).or_insert_with(|| "Pyrite".into());
    let pty_options = |shell: Option<tty::Shell>| tty::Options {
        shell,
        working_directory: options.cwd.clone(),
        drain_on_exit: true,
        env: env.clone(),
        #[cfg(windows)]
        escape_args: true,
    };
    if tried.is_empty() {
        return Ok((tty::new(&pty_options(None), size.window(), 0)?, None));
    }
    let mut last = std::io::Error::other("no program to run");
    for (program, args) in tried {
        match tty::new(&pty_options(Some(tty::Shell::new(program.clone(), args))), size.window(), 0) {
            Ok(pty) => return Ok((pty, Some(program))),
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests;
