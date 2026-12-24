//! Terminals in tabs (`terminal.*`, [`crate::cmd::terminal`]).
//!
//! A tab may hold a terminal ([`TerminalTab`]): what it runs and where are fixed when the tab
//! opens ([`Launch`]), from the settings; the window starts the program the first time it draws
//! the tab (it knows then how many cells fit), so a session without a window (the command line,
//! the tests) starts nothing. While the program runs, closing its tab asks first
//! (`workspace.closeTab` wants `discard`), and so does quitting (the window asks).
//!
//! The settings ([`Settings`]) are the user's, not a vault's: a shell is the computer's. The
//! desktop and Android apps keep them in the user's settings folder ([`Session::remember_terminal`]).
//!
//! The web has no terminal (a page can't start a program): the commands say so there, and the
//! emulator (`pyrite-terminal`) isn't part of the web build.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use crate::{CmdError, FileAccess, Session, io};

/// The settings' file, in the user's settings folder.
const FILE: &str = "terminal.json";
const MAX_FILE_BYTES: usize = 64 * 1024;
/// Longest program, argument, folder, variable or font name, in bytes.
pub const MAX_TEXT: usize = 4096;
/// Most arguments, variables, or fonts listed.
pub const MAX_ITEMS: usize = 64;
/// The text's size, in points.
pub const FONT_SIZES: std::ops::RangeInclusive<f64> = 6.0..=48.0;
/// The line's height, as a multiple of the font's own.
pub const LINE_HEIGHTS: std::ops::RangeInclusive<f64> = 0.8..=2.0;
/// Lines kept above the view.
pub const SCROLLBACKS: std::ops::RangeInclusive<f64> = 0.0..=100_000.0;
/// The room around the cells, in points.
pub const PADDINGS: std::ops::RangeInclusive<f64> = 0.0..=48.0;

/// Why the web has no terminal.
pub const NO_TERMINAL_HERE: &str = "the web version has no terminal: a page can't start a program";
/// Why there is no terminal where the system doesn't let an app start programs (iOS).
pub const NO_TERMINAL_SYSTEM: &str = "this system doesn't let an app start programs: no terminal here";

crate::choice! {
    /// Where a new terminal starts.
    pub enum StartIn default Vault {
        /// the vault's folder (the home folder without a vault)
        Vault = "vault",
        /// the open note's folder (the vault's without a note)
        Note = "note",
        /// the folder named in `folder`
        Folder = "folder",
    }
}

crate::choice! {
    /// The cursor's shape, until a program asks for another.
    pub enum CursorShape default Block {
        Block = "block",
        Bar = "bar",
        Underline = "underline",
    }
}

crate::choice! {
    /// What the bell does.
    pub enum Bell default Visual {
        /// the terminal flashes
        Visual = "visual",
        /// nothing
        None = "none",
    }
}

crate::choice! {
    /// A colour a terminal paints with: the 16 ANSI colours, then the text's, the background's,
    /// the cursor's and the selection's.
    pub enum Slot {
        Black = "black",
        Red = "red",
        Green = "green",
        Yellow = "yellow",
        Blue = "blue",
        Magenta = "magenta",
        Cyan = "cyan",
        White = "white",
        BrightBlack = "brightBlack",
        BrightRed = "brightRed",
        BrightGreen = "brightGreen",
        BrightYellow = "brightYellow",
        BrightBlue = "brightBlue",
        BrightMagenta = "brightMagenta",
        BrightCyan = "brightCyan",
        BrightWhite = "brightWhite",
        Foreground = "foreground",
        Background = "background",
        Cursor = "cursor",
        Selection = "selection",
    }
}

impl Slot {
    /// Its name in the settings.
    pub fn label(self) -> &'static str {
        match self {
            Slot::Black => "Black",
            Slot::Red => "Red",
            Slot::Green => "Green",
            Slot::Yellow => "Yellow",
            Slot::Blue => "Blue",
            Slot::Magenta => "Magenta",
            Slot::Cyan => "Cyan",
            Slot::White => "White",
            Slot::BrightBlack => "Bright black",
            Slot::BrightRed => "Bright red",
            Slot::BrightGreen => "Bright green",
            Slot::BrightYellow => "Bright yellow",
            Slot::BrightBlue => "Bright blue",
            Slot::BrightMagenta => "Bright magenta",
            Slot::BrightCyan => "Bright cyan",
            Slot::BrightWhite => "Bright white",
            Slot::Foreground => "Text",
            Slot::Background => "Background",
            Slot::Cursor => "Cursor",
            Slot::Selection => "Selection",
        }
    }

    /// The theme's variable that gives it when the user chose none (`--terminal-red`).
    pub fn var(self) -> String {
        let mut name = String::from("--terminal-");
        for c in self.as_str().chars() {
            if c.is_ascii_uppercase() {
                name.push('-');
            }
            name.push(c.to_ascii_lowercase());
        }
        name
    }
}

/// How terminals look and what they run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// The program (empty: the system's own shell).
    pub program: String,
    /// Its arguments, used with a program named.
    pub args: Vec<String>,
    /// The folder it starts in.
    pub start: StartIn,
    /// The folder for [`StartIn::Folder`]: absolute, or in the vault.
    pub folder: String,
    /// Variables added to the environment, `NAME=value` each.
    pub env: Vec<String>,
    /// Font families, in the order tried (none: the theme's monospace font).
    pub fonts: Vec<String>,
    /// The text's size in points (none: the theme's code size).
    pub font_size: Option<f64>,
    /// A line's height, times the text's.
    pub line_height: f64,
    /// The colours chosen, `#rrggbb` by slot ([`Slot::as_str`]); the others come from the theme.
    pub colors: BTreeMap<String, String>,
    /// The cursor's shape, until a program chooses another.
    pub cursor: CursorShape,
    /// Whether it blinks.
    pub blink: bool,
    /// Lines kept above the view.
    pub scrollback: u32,
    /// Selecting text copies it.
    pub copy_on_select: bool,
    /// What a bell does.
    pub bell: Bell,
    /// On a Mac, Option sends Meta (Escape first) rather than its own characters.
    pub option_as_meta: bool,
    /// Room around the text, in points.
    pub padding: f64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            program: String::new(),
            args: Vec::new(),
            start: StartIn::Vault,
            folder: String::new(),
            env: Vec::new(),
            fonts: Vec::new(),
            font_size: None,
            line_height: 1.0,
            colors: BTreeMap::new(),
            cursor: CursorShape::Block,
            blink: false,
            scrollback: 10_000,
            copy_on_select: false,
            bell: Bell::Visual,
            option_as_meta: false,
            padding: 6.0,
        }
    }
}

impl Settings {
    /// The colour the user chose for `slot`, if any.
    pub fn color(&self, slot: Slot) -> Option<&str> {
        self.colors.get(slot.as_str()).map(String::as_str)
    }

    /// The variables to add, `NAME=value` read (a line without a name is left out).
    pub fn variables(&self) -> Vec<(String, String)> {
        self.env
            .iter()
            .filter_map(|line| {
                let (name, value) = line.split_once('=')?;
                let name = name.trim();
                (!name.is_empty() && !name.contains(char::is_whitespace)).then(|| (name.to_string(), value.to_string()))
            })
            .collect()
    }

    /// Values read from a file or a command, within their bounds.
    fn bounded(mut self) -> Settings {
        let clamp = |v: f64, r: &std::ops::RangeInclusive<f64>| {
            if v.is_finite() { v.clamp(*r.start(), *r.end()) } else { *r.start() }
        };
        self.line_height = clamp(self.line_height, &LINE_HEIGHTS);
        self.font_size = self.font_size.map(|f| clamp(f, &FONT_SIZES));
        self.padding = clamp(self.padding, &PADDINGS);
        self.scrollback = self.scrollback.min(*SCROLLBACKS.end() as u32);
        for list in [&mut self.args, &mut self.env, &mut self.fonts] {
            list.truncate(MAX_ITEMS);
            list.retain(|t| t.len() <= MAX_TEXT);
        }
        self.colors.retain(|slot, c| Slot::parse(slot).is_some() && parse_hex(c).is_some());
        self
    }
}

/// `#rrggbb`, read.
pub fn parse_hex(c: &str) -> Option<[u8; 3]> {
    let hex = c.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let byte = |i: usize| hex.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok());
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// The terminals' settings, and where they are kept.
#[derive(Default)]
pub struct Terminals {
    /// How they look and what they run.
    pub settings: Settings,
    /// The user's settings folder, when the session's binary keeps them.
    folder: Option<PathBuf>,
}

impl Terminals {
    /// Read the settings kept in `folder`, and keep them there from now on.
    pub(crate) fn keep_in(&mut self, folder: PathBuf) {
        // An unreadable file: the defaults, and it is set aside when the settings are saved.
        let read: Option<Settings> =
            io::read_json(&FileAccess::Unrestricted, &folder.join(FILE), MAX_FILE_BYTES).ok().flatten();
        self.settings = read.unwrap_or_default().bounded();
        self.folder = Some(folder);
    }

    /// Take `settings`, and write them where they are kept.
    pub(crate) fn save(&mut self, settings: Settings) -> Result<(), CmdError> {
        let settings = settings.bounded();
        if let Some(folder) = &self.folder
            && settings != self.settings
        {
            io::write_json::<Settings>(&FileAccess::Unrestricted, &folder.join(FILE), MAX_FILE_BYTES, &settings)?;
        }
        self.settings = settings;
        Ok(())
    }
}

/// What a terminal runs, where: fixed when its tab opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    /// `None`: the system's own shell.
    pub program: Option<String>,
    /// Its arguments.
    pub args: Vec<String>,
    /// The folder it starts in; `None`: the program's own choice.
    pub cwd: Option<PathBuf>,
    /// Variables added to Pyrite's.
    pub env: Vec<(String, String)>,
}

/// A tab's terminal: what it runs, and the terminal once the window started it.
#[derive(Clone)]
pub struct TerminalTab {
    /// What it runs.
    pub launch: Launch,
    /// Shared by the tab's copies (a command's rollback keeps one): the same program.
    #[cfg(not(target_arch = "wasm32"))]
    live: Arc<OnceLock<Result<pyrite_terminal::Terminal, String>>>,
}

impl std::fmt::Debug for TerminalTab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalTab").field("launch", &self.launch).field("running", &self.running()).finish()
    }
}

impl TerminalTab {
    /// A tab about to run `launch`: the window starts it when it knows the room it has.
    pub fn new(launch: Launch) -> TerminalTab {
        TerminalTab {
            launch,
            #[cfg(not(target_arch = "wasm32"))]
            live: Arc::new(OnceLock::new()),
        }
    }

    /// Whether its program still runs (none started yet: no).
    pub fn running(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(t) = self.terminal() {
            return t.alive();
        }
        false
    }

    /// Its tab's title: the one the program gave, else the program's name.
    pub fn title(&self) -> String {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(t) = self.terminal() {
            return t.title().unwrap_or_else(|| t.name().to_string());
        }
        match &self.launch.program {
            Some(p) => pyrite_terminal_name(p),
            None => default_shell_name(),
        }
    }
}

/// A program's name for its tab (`bash`, `pwsh`).
#[cfg(not(target_arch = "wasm32"))]
fn pyrite_terminal_name(program: &str) -> String {
    pyrite_terminal::shell::program_name(program)
}

/// The system's shell's name for its tab.
#[cfg(not(target_arch = "wasm32"))]
fn default_shell_name() -> String {
    pyrite_terminal::shell::program_name(&pyrite_terminal::shell::default_name())
}

#[cfg(target_arch = "wasm32")]
fn pyrite_terminal_name(program: &str) -> String {
    program.rsplit(['/', '\\']).next().unwrap_or(program).to_string()
}

#[cfg(target_arch = "wasm32")]
fn default_shell_name() -> String {
    "sh".into()
}

#[cfg(not(target_arch = "wasm32"))]
impl TerminalTab {
    /// The terminal, once started.
    pub fn terminal(&self) -> Option<&pyrite_terminal::Terminal> {
        self.live.get().and_then(|r| r.as_ref().ok())
    }

    /// Why its program couldn't start, if it couldn't.
    pub fn failed(&self) -> Option<&str> {
        self.live.get().and_then(|r| r.as_ref().err()).map(String::as_str)
    }

    /// Start its program in a terminal of `size` (the first call only; later ones give what the
    /// first did).
    pub fn start(
        &self,
        options: &pyrite_terminal::Options,
        size: pyrite_terminal::Size,
        wake: pyrite_terminal::Wake,
    ) -> Result<&pyrite_terminal::Terminal, &str> {
        self.live.get_or_init(|| pyrite_terminal::Terminal::spawn(options, size, wake)).as_ref().map_err(String::as_str)
    }

    /// Give it `terminal` rather than start one (tests, benchmarks): whether it had none.
    pub fn attach(&self, terminal: pyrite_terminal::Terminal) -> bool {
        self.live.set(Ok(terminal)).is_ok()
    }
}

impl Session {
    /// Keep the terminals' settings in the user's settings folder: the app's, not a vault's.
    pub fn remember_terminal(&mut self) {
        if let Some(folder) = io::profile_dir() {
            self.terminals.keep_in(folder);
        }
    }

    /// What a terminal opened now runs, where.
    pub fn launch(&self) -> Launch {
        let t = &self.terminals.settings;
        let program = Some(t.program.trim().to_string()).filter(|p| !p.is_empty());
        let args = if program.is_some() { t.args.clone() } else { Vec::new() };
        Launch { program, args, cwd: self.start_folder(), env: t.variables() }
    }

    /// The folder a terminal opened now starts in (none: the program's own, the home folder).
    fn start_folder(&self) -> Option<PathBuf> {
        let t = &self.terminals.settings;
        let vault = self.vault_root.clone();
        match t.start {
            StartIn::Vault => vault,
            StartIn::Note => self.tab.path.as_deref().and_then(Path::parent).map(Path::to_path_buf).or(vault),
            StartIn::Folder => {
                let named = PathBuf::from(t.folder.trim());
                if t.folder.trim().is_empty() {
                    vault
                } else if named.is_absolute() {
                    Some(named)
                } else {
                    vault.map(|v| v.join(named)).or(Some(PathBuf::from(t.folder.trim())))
                }
            }
        }
    }

    /// The tabs whose terminal runs a program, in every window: closing the window asks first.
    pub fn running_terminals(&self) -> usize {
        self.tabs().iter().filter(|t| t.running).count()
    }

    /// The terminal of tab `id`, if it holds one.
    pub fn terminal_of(&self, id: u64) -> Option<&TerminalTab> {
        if self.tab.id == id {
            return self.tab.terminal.as_ref();
        }
        self.parked_terminal(id)
    }
}

/// Whether this build has terminals (`None`), or why not.
pub fn available(s: &Session) -> Option<&'static str> {
    if cfg!(target_arch = "wasm32") {
        Some(NO_TERMINAL_HERE)
    } else if !s.terminal {
        Some(NO_TERMINAL_SYSTEM)
    } else {
        None
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Session {
    /// The emulator's options for a terminal that runs `launch`.
    pub fn terminal_options(&self, launch: &Launch) -> pyrite_terminal::Options {
        let t = &self.terminals.settings;
        let shape = match t.cursor {
            CursorShape::Block => pyrite_terminal::CursorKind::Block,
            CursorShape::Bar => pyrite_terminal::CursorKind::Bar,
            CursorShape::Underline => pyrite_terminal::CursorKind::Underline,
        };
        pyrite_terminal::Options {
            program: launch.program.clone(),
            args: launch.args.clone(),
            cwd: launch.cwd.clone(),
            env: launch.env.clone(),
            scrollback: t.scrollback as usize,
            cursor: pyrite_terminal::CursorChoice { shape, blinking: t.blink },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_need_a_name() {
        let s = Settings {
            env: vec!["A=1".into(), "B = two words".into(), "=x".into(), "nothing".into(), "C D=1".into()],
            ..Settings::default()
        };
        assert_eq!(s.variables(), vec![("A".into(), "1".into()), ("B".into(), " two words".into())]);
    }

    #[test]
    fn a_slots_variable_is_the_themes() {
        assert_eq!(Slot::BrightMagenta.var(), "--terminal-bright-magenta");
        assert_eq!(Slot::Foreground.var(), "--terminal-foreground");
    }

    #[test]
    fn settings_read_from_a_file_stay_in_bounds() {
        let wild = Settings {
            line_height: f64::NAN,
            font_size: Some(1e9),
            padding: -5.0,
            scrollback: u32::MAX,
            colors: [
                ("red".into(), "#ff0000".into()),
                ("red2".into(), "#00ff00".into()),
                ("blue".into(), "blue".into()),
            ]
            .into_iter()
            .collect(),
            args: vec!["x".repeat(MAX_TEXT + 1), "ok".into()],
            ..Settings::default()
        }
        .bounded();
        assert_eq!((wild.line_height, wild.font_size, wild.padding, wild.scrollback), (0.8, Some(48.0), 0.0, 100_000));
        assert_eq!(wild.colors.len(), 1);
        assert_eq!(wild.args, vec!["ok".to_string()]);
        assert_eq!(parse_hex("#0a0B0c"), Some([10, 11, 12]));
        assert_eq!(parse_hex("#0a0b0"), None);
        assert_eq!(parse_hex("#éé0b0c"), None);
    }
}
