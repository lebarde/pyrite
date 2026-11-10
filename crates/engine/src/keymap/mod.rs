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
}

impl Mode {
    pub fn is_visual(self) -> bool {
        matches!(self, Mode::Visual | Mode::VisualLine)
    }
}

/// A stretch of the note an operator acts on: from `start` to `end` (excluded), or the whole
/// lines from `start`'s to `end`'s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: Pos,
    pub end: Pos,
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
    pub mode: Mode,
    /// The keys of a command typed only in part (`d2`, `"a`, `g`).
    pub pending: Vec<keys::Key>,
    pub registers: registers::Registers,
    /// How many rows of the note the window shows (`<C-d>` scrolls half of them); 0 when
    /// unknown.
    pub view_rows: usize,
    pub(crate) vim: vim::Memory,
}
