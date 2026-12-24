//! Keymaps: ways of typing other than the editor's own, chosen in Settings › Editor
//! (`editor.setKeymap`) and fed key by key (`keys.press`). The design, and what is done of
//! it, is in `docs/keymaps.md`.
//!
//! The parts are shared ([`keys`], [`motion`], [`object`], [`edit`], [`registers`]); a
//! keymap is a grammar over them ([`vim`]). Everything runs in the engine: a keymap works
//! the same from the window, the command line and agents, and is tested without a window.

pub mod edit;
pub mod keys;
pub mod motion;
pub mod object;
pub mod registers;
pub mod vim;

use pyrite_model::Pos;
use serde::Serialize;

crate::choice! {
    /// The way of typing in the editor.
    pub enum Keymap default Default {
        /// the editor's own keys
        Default = "default",
        /// Vim's modes: normal, insert, visual
        Vim = "vim",
    }
}

/// The biggest count a keymap takes (`9999dd`): a hostile caller could ask for a billion.
pub const MAX_COUNT: usize = 9999;

/// The mode a modal keymap is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// Keys are commands (`dw`, `p`).
    #[default]
    Normal,
    /// Keys type text.
    Insert,
    /// Motions extend a selection by characters; operators act on it.
    Visual,
    /// The same, by whole lines.
    VisualLine,
    /// The same, by a block of columns across lines (`<C-v>`).
    VisualBlock,
    /// Keys type over the characters under the caret (`R`).
    Replace,
}

impl Mode {
    /// Whether something is being selected.
    pub fn is_visual(self) -> bool {
        matches!(self, Mode::Visual | Mode::VisualLine | Mode::VisualBlock)
    }

    /// Whether what is typed goes into the note (insert and replace modes).
    pub fn types(self) -> bool {
        matches!(self, Mode::Insert | Mode::Replace)
    }
}

/// What the window shows, told by it at each frame: what Vim's screen motions need (`H` `M`
/// `L`, `gj` `gk`), which only the window's layout knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    /// The first and last lines in view.
    pub lines: Option<(usize, usize)>,
    /// The caret the rows below were found from: they hold while it stays there.
    pub from: Pos,
    /// Where the rows on screen below and above the caret's begin, at its column.
    pub row_down: Option<Pos>,
    /// See `row_down`.
    pub row_up: Option<Pos>,
}

/// A stretch of the note an operator acts on: from `start` to `end` (excluded), or the whole
/// lines from `start`'s to `end`'s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// Where it starts.
    pub start: Pos,
    /// Where it ends.
    pub end: Pos,
    /// Whole lines.
    pub lines: bool,
}

impl Span {
    /// The span between `a` and `b`, in order.
    pub fn between(a: Pos, b: Pos, lines: bool) -> Span {
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        Span { start, end, lines }
    }
}

/// What a keymap keeps between two keys: its mode, the keys of a command not finished yet,
/// its registers. One per window (as Vim's mode is), in [`crate::Session::keys`].
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The mode.
    pub mode: Mode,
    /// The keys of a command typed only in part (`d2`, `"a`, `g`).
    pub pending: Vec<keys::Key>,
    /// What was yanked and deleted.
    pub registers: registers::Registers,
    /// How many rows of the note the window shows (`<C-d>` scrolls half of them); 0 when
    /// unknown.
    pub view_rows: usize,
    /// What the window shows ([`Screen`]).
    pub screen: Screen,
    pub(crate) vim: vim::Memory,
}

impl State {
    /// In insert mode, whether `text` typed goes to the keymap (`keys.press`) rather than
    /// straight into the note: it begins one of Vim's insert mappings (`:imap jk <Esc>`), or
    /// follows keys held for one.
    pub fn takes_typed(&self, text: &str) -> bool {
        vim::takes_typed(self, text)
    }
}

/// The matches the note highlights, as `(start, end)` byte ranges of `text` (a block's), at
/// most [`MAX_HIGHLIGHTED`]: Vim's last search, while Vim is the keymap and `:nohlsearch`
/// hasn't hidden them.
pub fn highlighted(s: &crate::Session, text: &str) -> Vec<(usize, usize)> {
    if s.options.keymap != Keymap::Vim {
        return Vec::new();
    }
    let Some(re) = &s.keys.vim.highlighted else { return Vec::new() };
    re.find_iter(text).filter(|m| !m.is_empty()).take(MAX_HIGHLIGHTED).map(|m| (m.start(), m.end())).collect()
}

/// The most matches a line highlights.
pub const MAX_HIGHLIGHTED: usize = 500;
