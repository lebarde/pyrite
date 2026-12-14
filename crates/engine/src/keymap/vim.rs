//! Vim's grammar over the shared parts: `[count] [operator [count]] motion`, an operator and a
//! text object, an operator doubled for lines, visual mode selecting first. Keys come one at a
//! time; a command typed in part waits in [`State::pending`] (`d2` waits for its motion).
//!
//! What Vim does is the reference: its own documentation (`:help motion.txt`,
//! `:help change.txt`), not Obsidian's code. `docs/keymaps.md` lists what is done.

mod block;
mod ex;
mod map;
mod pattern;

use std::collections::BTreeMap;

use pyrite_model::Pos;
use serde_json::{Value, json};

use super::edit::{self, Case};
use super::keys::{self, Key};
use super::motion::{self, Context, Find, Motion, Reach, after_char, first_non_blank, last_char, line, line_len};
use super::object::{self, Object};
use super::registers::{self, Register};
use super::{MAX_COUNT, Mode, Span, State};
use crate::params::NoParams;
use crate::{CmdError, Selection, Session};

/// The label of the steps of undo Vim's commands make (the command's own).
const STEP: &str = "Press Keys";
/// The most text typed in insert mode that `.` repeats (more is not kept for it).
const MAX_REPEATED_TEXT: usize = keys::MAX_KEYS;
/// The most keys one `keys.press` runs, those `.` and macros replay included: `9999@a` of a
/// macro calling others would otherwise run for hours.
const KEY_BUDGET: usize = 100_000;
/// How deep macros may call macros (`@a` holding `@b`…).
const MAX_PLAY_DEPTH: u8 = 8;
/// The most marks kept (`a` to `z` in each tab, the oldest tabs' go first).
const MAX_MARKS: usize = 26 * 64;
/// The rows `<C-d>` scrolls half of, when the window hasn't said how many it shows.
const DEFAULT_VIEW_ROWS: usize = 30;
/// The most places the jump list keeps (`<C-o>`), as Vim's.
const MAX_JUMPS: usize = 100;

/// What Vim remembers between commands besides the mode.
#[derive(Clone, Debug, Default)]
pub(crate) struct Memory {
    /// The column `j` and `k` aim at (`usize::MAX` after `$`).
    column: Option<usize>,
    last_find: Option<Find>,
    /// Visual mode: where the selection started, and where its moving end is.
    anchor: Pos,
    head: Pos,
    /// The selection visual mode last showed: one the mouse made since is taken instead.
    shown: Option<Selection>,
    /// The keys of the last change, for `.`: the command, then what was typed after it.
    last_change: Vec<Key>,
    /// Insert mode, entered by these keys at this place (with this count): on `<Esc>`, what
    /// was typed since makes the change `.` repeats.
    insert: Option<Insert>,
    /// `.` is replaying: its keys are no new change.
    replaying: bool,
    /// The last `/` or `?`, for `n`, `N` and `:s//`.
    last_search: Option<Search>,
    /// The last search compiled, while its matches are highlighted in the note (Vim's
    /// `hlsearch`, on in Obsidian's Vim): from a search until `:nohlsearch`, and again on `n`.
    pub(crate) highlighted: Option<regex::Regex>,
    /// `:map` and its kin, and the keys that may begin a mapping.
    maps: map::Maps,
    /// The line typed at the bottom (`/`, `?`, `:`), until Enter or Escape.
    prompt: Option<Prompt>,
    /// `ma`: the marks, by tab and name.
    marks: BTreeMap<(u64, char), Pos>,
    /// Where the last jump left from (`''` goes back), in which tab.
    jumped_from: Option<(u64, Pos)>,
    /// The last visual selection (`gv`, `'<`, `'>`): its tab, ends and mode.
    last_visual: Option<(u64, Pos, Pos, Mode)>,
    /// `qa`: the macro being recorded, and the keys so far.
    recording: Option<(char, Vec<Key>)>,
    /// The last macro played (`@@`) and the last command line (`@:`).
    last_macro: Option<char>,
    last_ex: String,
    /// How deep macros are playing.
    playing: u8,
    /// The keys this `keys.press` may still run ([`KEY_BUDGET`]).
    budget: usize,
    /// Visual block mode reaches each line's end (`$`).
    block_to_end: bool,
    /// Visual block mode shows its lines as the editor's other cursors: they go when it ends.
    others_shown: bool,
    /// The places jumped from (`<C-o>`, `<C-i>`), with their tab, and where in the list the
    /// caret is (its length: past the last one).
    jumps: Vec<(u64, Pos)>,
    jump_at: usize,
}

/// The last search: its pattern (Vim's syntax) and its way.
#[derive(Clone, Debug)]
struct Search {
    pattern: String,
    forward: bool,
}

impl Memory {
    /// `search` is the last one, its matches highlighted.
    fn searched(&mut self, search: Search) {
        self.highlighted = pattern::compile(&search.pattern).ok();
        self.last_search = Some(search);
    }
}

/// What the line at the bottom is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromptKind {
    Search { forward: bool },
    Ex,
}

/// The line being typed at the bottom, and the command it ends (`d/foo<CR>` deletes up to the
/// match).
#[derive(Clone, Debug)]
struct Prompt {
    kind: PromptKind,
    text: String,
    count: Option<usize>,
    register: Option<char>,
    op: Option<Op>,
    /// The keys that opened it (`d/`), for `.`.
    keys: Vec<Key>,
}

impl Memory {
    /// Where mark `name` is in the active tab: `a` to `z`, `'` and `` ` `` (before the last
    /// jump), `<` and `>` (the last visual selection's ends).
    fn mark(&self, s: &Session, name: char) -> Option<Pos> {
        let tab = s.tab.id;
        let at = match name {
            'a'..='z' => self.marks.get(&(tab, name)).copied(),
            '\'' | '`' => self.jumped_from.filter(|(t, _)| *t == tab).map(|(_, p)| p),
            '<' => self.last_visual.filter(|v| v.0 == tab).map(|v| v.1.min(v.2)),
            '>' => self.last_visual.filter(|v| v.0 == tab).map(|v| v.1.max(v.2)),
            _ => None,
        }?;
        Some(s.tab.doc.clamp(at))
    }
}

/// Where a motion goes: one of the shared motions, or a place only Vim's memory knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Plain(Motion),
    /// `'a` (to its line) or `` `a `` (`exact`: to its place).
    Mark {
        name: char,
        exact: bool,
    },
    /// `n`, `N` (`reverse`): the last search again.
    Next {
        reverse: bool,
    },
    /// `*`, `#`: the word under the caret, searched.
    Word {
        forward: bool,
    },
    /// `H`, `M`, `L`: a line of those the window shows.
    Screen(ScreenLine),
    /// `gj`, `gk`: a row on screen down or up (a long line wraps into several).
    Row {
        down: bool,
    },
}

/// Which line of the window `H`, `M` and `L` go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScreenLine {
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Debug)]
struct Insert {
    keys: Vec<Key>,
    at: Pos,
    count: usize,
    /// Visual block's `I`, `A`, `c`: what is typed goes on the block's other lines too.
    block: Option<BlockInsert>,
    /// Replace mode: the characters typed over, for Backspace to put back (`None`: the line
    /// was longer by that one).
    replaced: Vec<Option<char>>,
}

/// Where visual block's insert goes on the block's other lines.
#[derive(Clone, Debug)]
struct BlockInsert {
    lines: std::ops::RangeInclusive<usize>,
    /// The character column (`None`: each line's end).
    col: Option<usize>,
    /// Short lines are filled with spaces up to the column (`A`).
    pad: bool,
}

/// An operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Delete,
    Change,
    Yank,
    Indent,
    Unindent,
    Case(Case),
}

/// What an operator acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Motion(Move),
    Object(Object, bool),
    /// The operator doubled (`dd`): `count` lines.
    Lines,
    /// `d/`, `d?`: up to the match of a pattern typed next.
    Search {
        forward: bool,
    },
}

/// How insert mode is entered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    /// `i`
    Before,
    /// `a`
    After,
    /// `I`
    LineStart,
    /// `A`
    LineEnd,
    /// `o`
    Below,
    /// `O`
    Above,
}

/// A command of normal or visual mode, read from its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Move(Move),
    Operate(Op, Target),
    Insert(Entry),
    Visual(Mode),
    /// `x` `X` `D` `C` `Y` `s` `S`: short for an operator and its motion.
    Put {
        after: bool,
    },
    Replace(char),
    ToggleCase,
    Join,
    Undo,
    Redo,
    Repeat,
    /// Visual mode: `o`, the other end.
    OtherEnd,
    /// Visual mode: `i` or `a` and an object: the selection becomes it.
    Select(Object, bool),
    /// `/`, `?`, `:`: a line to type at the bottom.
    Prompt(PromptKind),
    /// `ma`
    SetMark(char),
    /// `qa`: record a macro (`q` again stops).
    Record(char),
    /// `@a`, `@@`, `@:`
    Play(char),
    /// `<C-d>`, `<C-u>`: half the window's rows down or up.
    Scroll {
        down: bool,
    },
    /// `gv`: the last visual selection again.
    Reselect,
    Escape,
    /// `R`: replace mode.
    ReplaceMode,
    /// `<C-o>` (`back`), `<C-i>`: through the jump list.
    Jump {
        back: bool,
    },
    /// Visual block's `I` and `A` (`append`): typed on every line of the block.
    BlockInsert {
        append: bool,
    },
    /// Visual block's `O`: the other column on the same line.
    OtherColumn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cmd {
    register: Option<char>,
    count: Option<usize>,
    act: Act,
}

/// What the keys typed so far make.
#[derive(Debug, PartialEq, Eq)]
enum Parsed {
    /// A command, waiting for more keys.
    More,
    /// No command: the keys are dropped (Vim beeps).
    Bad,
    Done(Cmd),
}

/// A count's digits from `keys[*i]` on (`0` alone is a motion, not a count).
fn count(keys: &[Key], i: &mut usize) -> Option<usize> {
    let mut n: Option<usize> = None;
    while let Some(Key::Char(c)) = keys.get(*i) {
        let Some(d) = c.to_digit(10) else { break };
        if d == 0 && n.is_none() {
            break;
        }
        n = Some(n.unwrap_or(0).saturating_mul(10).saturating_add(d as usize).min(MAX_COUNT));
        *i += 1;
    }
    n
}

fn times(a: Option<usize>, b: Option<usize>) -> Option<usize> {
    match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(1).saturating_mul(b.unwrap_or(1)).min(MAX_COUNT)),
    }
}

/// The motion `keys` start with, and how many keys it took.
fn motion_of(keys: &[Key]) -> Result<(Move, usize), Parsed> {
    let Some(&first) = keys.first() else { return Err(Parsed::More) };
    let one = |m| Ok((Move::Plain(m), 1));
    match first {
        Key::Char('h') | Key::Left => one(Motion::Left),
        Key::Char('l') | Key::Right => one(Motion::Right),
        Key::Char('j') | Key::Down => one(Motion::Down),
        Key::Char('k') | Key::Up => one(Motion::Up),
        Key::Backspace => one(Motion::Back),
        Key::Char(' ') => one(Motion::Forward),
        Key::Enter | Key::Char('+') => one(Motion::NextLineStart),
        Key::Char('-') => one(Motion::PrevLineStart),
        Key::Char('w') => one(Motion::WordStart { big: false }),
        Key::Char('W') => one(Motion::WordStart { big: true }),
        Key::Char('e') => one(Motion::WordEnd { big: false }),
        Key::Char('E') => one(Motion::WordEnd { big: true }),
        Key::Char('b') => one(Motion::WordBack { big: false }),
        Key::Char('B') => one(Motion::WordBack { big: true }),
        Key::Char('0') | Key::Home => one(Motion::LineStart),
        Key::Char('^') => one(Motion::FirstNonBlank),
        Key::Char('$') | Key::End => one(Motion::LineEnd),
        Key::Char('G') => one(Motion::LastLine),
        Key::Char(';') => one(Motion::RepeatFind { reverse: false }),
        Key::Char(',') => one(Motion::RepeatFind { reverse: true }),
        Key::Char('%') => one(Motion::MatchBracket),
        Key::Char('{') => one(Motion::ParagraphBack),
        Key::Char('}') => one(Motion::ParagraphForward),
        Key::Char('n') => Ok((Move::Next { reverse: false }, 1)),
        Key::Char('N') => Ok((Move::Next { reverse: true }, 1)),
        Key::Char('*') => Ok((Move::Word { forward: true }, 1)),
        Key::Char('#') => Ok((Move::Word { forward: false }, 1)),
        Key::Char('H') => Ok((Move::Screen(ScreenLine::Top), 1)),
        Key::Char('M') => Ok((Move::Screen(ScreenLine::Middle), 1)),
        Key::Char('L') => Ok((Move::Screen(ScreenLine::Bottom), 1)),
        Key::Char(c @ ('\'' | '`')) => match keys.get(1) {
            None => Err(Parsed::More),
            Some(Key::Char(name)) => Ok((Move::Mark { name: *name, exact: c == '`' }, 2)),
            Some(_) => Err(Parsed::Bad),
        },
        Key::Char(c @ ('f' | 'F' | 't' | 'T')) => match keys.get(1) {
            None => Err(Parsed::More),
            Some(Key::Char(ch)) => Ok((
                Move::Plain(Motion::Find(Find { ch: *ch, forward: c.is_lowercase(), till: c == 't' || c == 'T' })),
                2,
            )),
            Some(_) => Err(Parsed::Bad),
        },
        Key::Char('g') => match keys.get(1) {
            None => Err(Parsed::More),
            Some(Key::Char('g')) => Ok((Move::Plain(Motion::FirstLine), 2)),
            Some(Key::Char('e')) => Ok((Move::Plain(Motion::WordEndBack { big: false }), 2)),
            Some(Key::Char('E')) => Ok((Move::Plain(Motion::WordEndBack { big: true }), 2)),
            Some(Key::Char('j')) => Ok((Move::Row { down: true }, 2)),
            Some(Key::Char('k')) => Ok((Move::Row { down: false }, 2)),
            Some(_) => Err(Parsed::Bad),
        },
        _ => Err(Parsed::Bad),
    }
}

/// The operator `keys` start with (`d`, `g~`), and how many keys it took.
fn operator_of(keys: &[Key]) -> Option<Result<(Op, usize), Parsed>> {
    let op = |o| Some(Ok((o, 1)));
    match keys.first()? {
        Key::Char('d') => op(Op::Delete),
        Key::Char('c') => op(Op::Change),
        Key::Char('y') => op(Op::Yank),
        Key::Char('>') => op(Op::Indent),
        Key::Char('<') => op(Op::Unindent),
        Key::Char('g') => match keys.get(1) {
            None => Some(Err(Parsed::More)),
            Some(Key::Char('~')) => Some(Ok((Op::Case(Case::Toggle), 2))),
            Some(Key::Char('u')) => Some(Ok((Op::Case(Case::Lower), 2))),
            Some(Key::Char('U')) => Some(Ok((Op::Case(Case::Upper), 2))),
            Some(_) => None,
        },
        _ => None,
    }
}

/// Read the keys of one command of `mode`.
fn parse(keys: &[Key], mode: Mode) -> Parsed {
    let mut i = 0;
    let mut register = None;
    if keys.first() == Some(&Key::Char('"')) {
        match keys.get(1) {
            None => return Parsed::More,
            Some(Key::Char(c)) if registers::is_name(*c) => register = Some(*c),
            Some(_) => return Parsed::Bad,
        }
        i = 2;
    }
    let first_count = count(keys, &mut i);
    let rest = keys.get(i..).unwrap_or(&[]);
    let Some(&key) = rest.first() else { return Parsed::More };
    let done = |count, act| Parsed::Done(Cmd { register, count, act });
    if key.escapes() {
        return done(None, Act::Escape);
    }
    if mode == Mode::VisualBlock {
        let block = match key {
            Key::Char('I') => Some(Act::BlockInsert { append: false }),
            Key::Char('A') => Some(Act::BlockInsert { append: true }),
            Key::Char('O') => Some(Act::OtherColumn),
            _ => None,
        };
        if let Some(act) = block {
            return done(first_count, act);
        }
    }
    if let Some(act) = if mode.is_visual() { visual_key(key) } else { normal_key(key) } {
        return done(first_count, act);
    }
    let named = |pick: fn(char) -> Option<Act>| match rest.get(1) {
        None => Parsed::More,
        Some(Key::Char(c)) => pick(*c).map_or(Parsed::Bad, |act| done(first_count, act)),
        Some(_) => Parsed::Bad,
    };
    match key {
        Key::Char('m') if !mode.is_visual() => return named(|c| c.is_ascii_lowercase().then_some(Act::SetMark(c))),
        Key::Char('q') if !mode.is_visual() => {
            return named(|c| c.is_ascii_alphabetic().then_some(Act::Record(c)));
        }
        Key::Char('@') if !mode.is_visual() => {
            return named(|c| (c.is_ascii_alphabetic() || matches!(c, '@' | ':' | '"')).then_some(Act::Play(c)));
        }
        Key::Char('g') if rest.get(1) == Some(&Key::Char('v')) && !mode.is_visual() => {
            return done(first_count, Act::Reselect);
        }
        Key::Char('r') => {
            return match rest.get(1) {
                None => Parsed::More,
                Some(Key::Char(c)) => done(first_count, Act::Replace(*c)),
                Some(Key::Enter) => done(first_count, Act::Replace('\n')),
                Some(_) => Parsed::Bad,
            };
        }
        Key::Char(c @ ('i' | 'a')) if mode.is_visual() => {
            return match rest.get(1) {
                None => Parsed::More,
                Some(Key::Char(o)) => {
                    Object::named(*o).map_or(Parsed::Bad, |obj| done(first_count, Act::Select(obj, c == 'i')))
                }
                Some(_) => Parsed::Bad,
            };
        }
        _ => {}
    }
    if !mode.is_visual()
        && let Some(found) = operator_of(rest)
    {
        let (op, used) = match found {
            Ok(found) => found,
            Err(p) => return p,
        };
        let mut j = used;
        let second_count = count(rest, &mut j);
        let after = rest.get(j..).unwrap_or(&[]);
        let n = times(first_count, second_count);
        // The operator doubled: `dd`, `g~~` or `g~g~`.
        let doubled = rest.get(used - 1).is_some_and(|last| after.first() == Some(last))
            || (used == 2 && after.len() >= 2 && after.get(..2) == rest.get(..2));
        if doubled {
            return done(n, Act::Operate(op, Target::Lines));
        }
        if let Some(Key::Char(c @ ('i' | 'a'))) = after.first() {
            return match after.get(1) {
                None => Parsed::More,
                Some(Key::Char(o)) => Object::named(*o)
                    .map_or(Parsed::Bad, |obj| done(n, Act::Operate(op, Target::Object(obj, *c == 'i')))),
                Some(_) => Parsed::Bad,
            };
        }
        if after.first().is_some_and(|k| k.escapes()) {
            return Parsed::Bad;
        }
        if let Some(Key::Char(c @ ('/' | '?'))) = after.first() {
            return done(n, Act::Operate(op, Target::Search { forward: *c == '/' }));
        }
        return match motion_of(after) {
            Ok((m, _)) => done(n, Act::Operate(op, Target::Motion(m))),
            Err(p) => p,
        };
    }
    match motion_of(rest) {
        Ok((m, _)) => done(first_count, Act::Move(m)),
        Err(p) => p,
    }
}

/// The one-key commands of normal mode.
fn normal_key(key: Key) -> Option<Act> {
    let short = |op, m| Some(Act::Operate(op, Target::Motion(Move::Plain(m))));
    match key {
        Key::Char('i') => Some(Act::Insert(Entry::Before)),
        Key::Char('a') => Some(Act::Insert(Entry::After)),
        Key::Char('I') => Some(Act::Insert(Entry::LineStart)),
        Key::Char('A') => Some(Act::Insert(Entry::LineEnd)),
        Key::Char('o') => Some(Act::Insert(Entry::Below)),
        Key::Char('O') => Some(Act::Insert(Entry::Above)),
        Key::Char('v') => Some(Act::Visual(Mode::Visual)),
        Key::Char('V') => Some(Act::Visual(Mode::VisualLine)),
        Key::Char('x') | Key::Delete => short(Op::Delete, Motion::Right),
        Key::Char('X') => short(Op::Delete, Motion::Left),
        Key::Char('D') => short(Op::Delete, Motion::LineEnd),
        Key::Char('C') => short(Op::Change, Motion::LineEnd),
        Key::Char('s') => short(Op::Change, Motion::Right),
        Key::Char('S') => Some(Act::Operate(Op::Change, Target::Lines)),
        Key::Char('Y') => Some(Act::Operate(Op::Yank, Target::Lines)),
        Key::Char('p') => Some(Act::Put { after: true }),
        Key::Char('P') => Some(Act::Put { after: false }),
        Key::Char('~') => Some(Act::ToggleCase),
        Key::Char('J') => Some(Act::Join),
        Key::Char('u') => Some(Act::Undo),
        Key::Ctrl('r') => Some(Act::Redo),
        Key::Char('.') => Some(Act::Repeat),
        Key::Char('R') => Some(Act::ReplaceMode),
        Key::Ctrl('o') => Some(Act::Jump { back: true }),
        Key::Ctrl('i') | Key::Tab => Some(Act::Jump { back: false }),
        _ => line_key(key),
    }
}

/// The keys both normal and visual modes take: the line at the bottom, scrolling.
fn line_key(key: Key) -> Option<Act> {
    match key {
        Key::Char('/') => Some(Act::Prompt(PromptKind::Search { forward: true })),
        Key::Char('?') => Some(Act::Prompt(PromptKind::Search { forward: false })),
        Key::Char(':') => Some(Act::Prompt(PromptKind::Ex)),
        Key::Ctrl('d') => Some(Act::Scroll { down: true }),
        Key::Ctrl('u') => Some(Act::Scroll { down: false }),
        // Visual block: Vim's own `<C-q>` too, where `<C-v>` pastes.
        Key::Ctrl('v' | 'q') => Some(Act::Visual(Mode::VisualBlock)),
        _ => None,
    }
}

/// The one-key commands of visual mode: operators act on the selection at once.
fn visual_key(key: Key) -> Option<Act> {
    let on = |op| Some(Act::Operate(op, Target::Lines));
    match key {
        Key::Char('d' | 'x') | Key::Delete => on(Op::Delete),
        Key::Char('c' | 's') => on(Op::Change),
        Key::Char('y') => on(Op::Yank),
        Key::Char('>') => on(Op::Indent),
        Key::Char('<') => on(Op::Unindent),
        Key::Char('~') => on(Op::Case(Case::Toggle)),
        Key::Char('u') => on(Op::Case(Case::Lower)),
        Key::Char('U') => on(Op::Case(Case::Upper)),
        Key::Char('J') => Some(Act::Join),
        Key::Char('p' | 'P') => Some(Act::Put { after: true }),
        Key::Char('o') => Some(Act::OtherEnd),
        Key::Char('v') => Some(Act::Visual(Mode::Visual)),
        Key::Char('V') => Some(Act::Visual(Mode::VisualLine)),
        _ => line_key(key),
    }
}

/// What a `keys.press` answers.
pub struct Pressed {
    /// Whether Vim took the keys (an `<Esc>` in normal mode with nothing waiting is left to
    /// the window: it closes what Escape closes).
    pub handled: bool,
    /// Text a command put on the clipboard (`"+y`).
    pub copied: Option<String>,
}

/// Press `keys` in Vim, one after the other, through the mappings (`:map`).
pub fn press(s: &mut Session, st: &mut State, keys: &[Key]) -> Result<Pressed, CmdError> {
    st.vim.budget = KEY_BUDGET;
    st.vim.playing = 0;
    st.vim.replaying = false;
    st.vim.maps.depth = 0;
    read_vimrc(s, st);
    feed_mapped(s, st, keys)
}

/// The vault's `.obsidian.vimrc`, its mappings (and `let mapleader`) only, read when Vim
/// first takes keys in the vault. A line that can't be read is skipped (the file is often
/// shared with Obsidian's plugins, which know more commands).
fn read_vimrc(s: &Session, st: &mut State) {
    let Some(root) = s.vault_root.as_ref() else { return };
    if st.vim.maps.read_for.as_ref() == Some(root) {
        return;
    }
    st.vim.maps.read_for = Some(root.clone());
    let path = root.join(".obsidian.vimrc");
    let Ok(text) = crate::io::read_text(&s.access, &path, map::MAX_VIMRC) else { return };
    for line in map::vimrc_lines(&text) {
        if let Err(e) = ex::mapping(st, line) {
            crate::log::debug(&format!(".obsidian.vimrc: {line}: {e}"));
        }
    }
}

/// Run `keys` through the mappings: keys that begin a longer mapping are held for the next
/// key; a mapping's keys run its right side (mapped again unless it came from `:noremap`).
/// Only keys pressed are mapped: `.` and macros replay keys already mapped.
fn feed_mapped(s: &mut Session, st: &mut State, keys: &[Key]) -> Result<Pressed, CmdError> {
    let mut out = Pressed { handled: true, copied: None };
    for key in keys {
        let on = map::On::of(st.mode).filter(|on| {
            st.vim.prompt.is_none()
                // Nothing typed yet but a count: a mapping's keys start a command.
                && st.pending.iter().all(|k| matches!(k, Key::Char(c) if c.is_ascii_digit()))
                && st.vim.maps.any(*on)
        });
        let Some(on) = on else {
            out = merge(out, feed(s, st, std::slice::from_ref(key))?);
            continue;
        };
        st.vim.maps.held.push(*key);
        loop {
            let held = st.vim.maps.held.clone();
            if held.is_empty() {
                break;
            }
            match st.vim.maps.find(on, &held) {
                map::Found::Wait => break,
                map::Found::Use { used, rhs, again } => {
                    st.vim.maps.held = held.get(used..).unwrap_or_default().to_vec();
                    let rest = std::mem::take(&mut st.vim.maps.held);
                    if st.vim.maps.depth >= map::MAX_DEPTH {
                        return Err(CmdError::Failed(format!("mappings more than {} deep", map::MAX_DEPTH)));
                    }
                    st.vim.maps.depth += 1;
                    let ran = if again { feed_mapped(s, st, &rhs) } else { feed(s, st, &rhs) };
                    st.vim.maps.depth -= 1;
                    out = merge(out, ran?);
                    st.vim.maps.held = rest;
                }
                map::Found::Plain => {
                    // The first key is itself; the others may still begin a mapping.
                    let (first, others) = held.split_at(1);
                    st.vim.maps.held = others.to_vec();
                    out = merge(out, feed(s, st, first)?);
                }
            }
            if map::On::of(st.mode) != Some(on) {
                // The mode changed: the keys held are mapped in the new one.
                let rest = std::mem::take(&mut st.vim.maps.held);
                out = merge(out, feed_mapped(s, st, &rest)?);
                break;
            }
        }
    }
    Ok(out)
}

/// In insert mode, whether `text` typed goes to Vim's mappings ([`map::Maps::takes_typed`])
/// rather than straight into the note.
pub(crate) fn takes_typed(st: &State, text: &str) -> bool {
    st.mode == Mode::Insert && st.vim.maps.takes_typed(text)
}

/// What two runs of keys did, together: the last one's `handled`, any text copied.
fn merge(a: Pressed, b: Pressed) -> Pressed {
    Pressed { handled: b.handled, copied: b.copied.or(a.copied) }
}

/// Run `keys`: those pressed, or those `.` and macros replay.
fn feed(s: &mut Session, st: &mut State, keys: &[Key]) -> Result<Pressed, CmdError> {
    let mut out = Pressed { handled: true, copied: None };
    for key in keys {
        out.handled = true;
        st.vim.budget =
            st.vim.budget.checked_sub(1).ok_or_else(|| {
                CmdError::Failed(format!("more than {KEY_BUDGET} keys at once (a macro or a repeat)"))
            })?;
        if st.mode.types() {
            if st.mode == Mode::Replace {
                replace_key(s, st, *key)?;
            } else {
                insert_key(s, st, *key)?;
            }
            settle(s, st);
            continue;
        }
        if record_key(st, *key) {
            continue;
        }
        if st.vim.prompt.is_some() {
            if let Some(text) = prompt_key(s, st, *key)? {
                out.copied = Some(text);
            }
            settle(s, st);
            continue;
        }
        adopt_selection(s, st);
        st.pending.push(*key);
        match parse(&st.pending, st.mode) {
            Parsed::More => {}
            Parsed::Bad => st.pending.clear(),
            Parsed::Done(cmd) => {
                let typed = std::mem::take(&mut st.pending);
                if cmd.act == Act::Escape && st.mode == Mode::Normal && typed.len() == 1 {
                    out.handled = false;
                }
                if let Some(text) = run(s, st, cmd, &typed)? {
                    out.copied = Some(text);
                }
            }
        }
        settle(s, st);
    }
    Ok(out)
}

/// A selection made with the mouse since the last key becomes visual mode's; in normal mode,
/// one with text in it starts visual mode, as in Vim.
fn adopt_selection(s: &mut Session, st: &mut State) {
    let sel = s.tab.sel;
    if (st.mode.is_visual() && st.vim.shown != Some(sel)) || (st.mode == Mode::Normal && !sel.is_collapsed()) {
        if st.mode == Mode::Normal {
            st.mode = Mode::Visual;
        }
        st.vim.anchor = sel.anchor;
        st.vim.head = if sel.focus > sel.anchor {
            s.tab.doc.prev(sel.focus).unwrap_or(sel.focus).max(sel.anchor)
        } else {
            sel.focus
        };
    }
}

/// After a key: normal mode's caret sits on a character, visual mode shows its selection.
fn settle(s: &mut Session, st: &mut State) {
    // The block's other lines, shown as the editor's other cursors, go when it ends.
    if st.mode != Mode::VisualBlock && std::mem::take(&mut st.vim.others_shown) {
        s.tab.others.clear();
    }
    let doc = &s.tab.doc;
    match st.mode {
        Mode::Normal => {
            let p = doc.clamp(s.tab.sel.focus);
            s.tab.sel = Selection::caret(Pos::new(p.block, p.off.min(last_char(doc, p.block))));
        }
        Mode::Visual | Mode::VisualLine => {
            let (a, h) = (doc.clamp(st.vim.anchor), doc.clamp(st.vim.head));
            let sel = if st.mode == Mode::VisualLine {
                let end = |b| Pos::new(b, line_len(doc, b));
                if a.block <= h.block {
                    Selection { anchor: Pos::new(a.block, 0), focus: end(h.block) }
                } else {
                    Selection { anchor: end(a.block), focus: Pos::new(h.block, 0) }
                }
            } else if a <= h {
                Selection { anchor: a, focus: after_char(doc, h) }
            } else {
                Selection { anchor: after_char(doc, a), focus: h }
            };
            s.tab.sel = sel;
            st.vim.shown = Some(sel);
            st.vim.last_visual = Some((s.tab.id, a, h, st.mode));
        }
        Mode::VisualBlock => {
            let (a, h) = (doc.clamp(st.vim.anchor), doc.clamp(st.vim.head));
            let (main, others) = block::Block::between(doc, a, h, st.vim.block_to_end).selections(doc, h);
            s.tab.sel = main;
            s.tab.others = others;
            st.vim.others_shown = true;
            st.vim.shown = Some(main);
            st.vim.last_visual = Some((s.tab.id, a, h, st.mode));
        }
        Mode::Insert | Mode::Replace => {}
    }
}

/// A key of replace mode: a character types over the one under the caret (after the line's
/// end, it adds); Backspace steps back and puts back what was typed over.
fn replace_key(s: &mut Session, st: &mut State, key: Key) -> Result<(), CmdError> {
    if key.escapes() {
        return leave_insert(s, st);
    }
    let Some(ins) = st.vim.insert.as_mut() else { return Ok(()) };
    match key {
        Key::Char(c) => {
            let over = motion::char_at(&s.tab.doc, s.tab.sel.focus);
            ins.replaced.push(over);
            s.one_step(STEP, |s| overwrite(s, &c.to_string()))
        }
        Key::Tab => {
            ins.replaced.push(motion::char_at(&s.tab.doc, s.tab.sel.focus));
            s.one_step(STEP, |s| overwrite(s, "\t"))
        }
        Key::Backspace => {
            let at = s.tab.sel.focus;
            let Some(back) = s.tab.doc.prev(at).filter(|p| p.block == at.block && *p >= ins.at) else {
                // Before where replace mode began, Backspace only moves, as in Vim.
                let left = s.tab.doc.prev(at).filter(|p| p.block == at.block).unwrap_or(at);
                s.tab.sel = Selection::caret(left);
                return Ok(());
            };
            let original = ins.replaced.pop().flatten();
            s.one_step(STEP, |s| {
                s.tab.doc.delete_range(back, at)?;
                if let Some(o) = original {
                    s.tab.doc.insert_text(back, &o.to_string())?;
                }
                s.tab.sel = Selection::caret(back);
                Ok(())
            })
        }
        Key::Enter => {
            // A line break is added, never typed over; Backspace stops at it.
            s.one_step(STEP, |s| s.run("text.enter", &json!({})).map(|_| ()))?;
            if let Some(ins) = st.vim.insert.as_mut() {
                ins.replaced.clear();
                ins.at = s.tab.sel.focus;
            }
            Ok(())
        }
        _ => insert_key(s, st, key),
    }
}

/// Type `text` over the characters from the caret (adding past the line's end); the caret after.
fn overwrite(s: &mut Session, text: &str) -> Result<(), CmdError> {
    let at = s.tab.sel.focus;
    let rest = line(&s.tab.doc, at.block).get(at.off..).unwrap_or("");
    let over: usize = rest.chars().take(text.chars().count()).map(char::len_utf8).sum();
    s.tab.doc.delete_range(at, Pos::new(at.block, at.off + over))?;
    let end = s.tab.doc.insert_text(at, text)?;
    s.tab.sel = Selection::caret(end);
    Ok(())
}

/// A key of insert mode: typed into the note, as the editor types it.
fn insert_key(s: &mut Session, st: &mut State, key: Key) -> Result<(), CmdError> {
    if key.escapes() {
        return leave_insert(s, st);
    }
    let (id, params) = match key {
        Key::Char(c) => ("text.insert", json!({"text": c.to_string()})),
        Key::Enter => ("text.enter", json!({})),
        Key::Backspace => ("text.deleteBackward", json!({})),
        Key::Delete => ("text.deleteForward", json!({})),
        Key::Tab => ("text.insert", json!({"text": "\t"})),
        Key::Left => ("caret.left", json!({})),
        Key::Right => ("caret.right", json!({})),
        Key::Up => ("caret.up", json!({})),
        Key::Down => ("caret.down", json!({})),
        Key::Home => ("caret.lineStart", json!({})),
        Key::End => ("caret.lineEnd", json!({})),
        _ => return Ok(()),
    };
    s.one_step(STEP, |s| s.run(id, &params).map(|_| ()))
}

/// `<Esc>` in insert mode: back to normal mode, the caret a character back; what was typed
/// since insert mode began makes the change `.` repeats (and is typed again for a count).
fn leave_insert(s: &mut Session, st: &mut State) -> Result<(), CmdError> {
    let replacing = st.mode == Mode::Replace;
    st.mode = Mode::Normal;
    let caret = s.tab.sel.focus;
    if let Some(ins) = st.vim.insert.take() {
        let typed = (ins.at <= caret).then(|| s.tab.doc.text_range(ins.at, caret).ok()).flatten().unwrap_or_default();
        let more_len = typed.len().saturating_mul(ins.count.saturating_sub(1));
        if more_len > pyrite_model::MAX_DOC_BYTES {
            return Err(CmdError::Failed(format!("typing that {} times would make the note too long", ins.count)));
        }
        if ins.count > 1 && !typed.is_empty() {
            let more = typed.repeat(ins.count - 1);
            s.one_step(STEP, |s| {
                if replacing {
                    return overwrite(s, &more);
                }
                let end = s.tab.doc.insert_text(s.tab.sel.focus, &more)?;
                s.tab.sel = Selection::caret(end);
                Ok(())
            })?;
        }
        // Visual block's insert: what was typed on the first line goes on the others (a line
        // break typed makes it an ordinary insert, as in Vim). The caret back on the corner.
        if let Some(bi) = &ins.block
            && !typed.is_empty()
            && !typed.contains('\n')
        {
            s.one_step(STEP, |s| {
                block::insert_at_column(&mut s.tab.doc, bi.lines.clone(), bi.col, &typed, bi.pad)?;
                s.tab.sel = Selection::caret(ins.at);
                Ok(())
            })?;
            return Ok(());
        }
        let typed_keys: Vec<Key> = typed.chars().map(|c| if c == '\n' { Key::Enter } else { Key::Char(c) }).collect();
        if !st.vim.replaying && typed.len() <= MAX_REPEATED_TEXT {
            let mut change = ins.keys;
            change.extend(typed_keys.iter().copied());
            change.push(Key::Esc);
            st.vim.last_change = change;
        }
        // A macro being recorded gets what was typed (the window types it, not `keys.press`).
        if st.vim.playing == 0
            && !st.vim.replaying
            && let Some((_, rec)) = st.vim.recording.as_mut()
        {
            rec.extend(typed_keys);
            rec.push(Key::Esc);
            rec.truncate(keys::MAX_KEYS);
        }
    }
    let p = s.tab.sel.focus;
    let back = line(&s.tab.doc, p.block).get(..p.off).and_then(|t| t.char_indices().next_back()).map_or(0, |(i, _)| i);
    s.tab.sel = Selection::caret(Pos::new(p.block, back));
    Ok(())
}

/// Run one command. Answers text put on the clipboard.
fn run(s: &mut Session, st: &mut State, cmd: Cmd, typed: &[Key]) -> Result<Option<String>, CmdError> {
    let n = cmd.count.unwrap_or(1);
    let changes = matches!(
        cmd.act,
        Act::Operate(op, _) if op != Op::Yank
    ) || matches!(cmd.act, Act::Put { .. } | Act::Replace(_) | Act::ToggleCase | Act::Join);
    if changes && !st.vim.replaying && !st.mode.is_visual() {
        st.vim.last_change = typed.to_vec();
    }
    let keeps_column = matches!(cmd.act, Act::Move(Move::Plain(m)) if m.keeps_column() || m == Motion::LineEnd);
    let copied = match cmd.act {
        Act::Escape => {
            if st.mode.is_visual() {
                s.tab.sel = Selection::caret(st.vim.head);
            }
            st.mode = Mode::Normal;
            None
        }
        Act::Move(mv) => {
            move_by(s, st, mv, cmd.count)?;
            None
        }
        Act::Operate(op, _) if st.mode == Mode::VisualBlock && !matches!(op, Op::Indent | Op::Unindent) => {
            block_operate(s, st, op, cmd.register, typed)?
        }
        Act::Replace(c) if st.mode.is_visual() => {
            replace_selection(s, st, c)?;
            None
        }
        Act::Operate(op, Target::Search { forward }) => {
            open_prompt(st, PromptKind::Search { forward }, cmd, Some(op), typed);
            None
        }
        Act::Operate(op, target) => match operate_on(s, st, op, target, cmd, typed)? {
            Some(copied) => copied,
            // Nothing to act on: nothing done, the column kept.
            None => return Ok(None),
        },
        Act::Insert(entry) => {
            s.one_step(STEP, |s| open_for(s, entry))?;
            enter_insert(s, st, typed, if matches!(entry, Entry::Below | Entry::Above) { 1 } else { n });
            None
        }
        Act::Visual(mode) => {
            toggle_visual(s, st, mode);
            None
        }
        Act::OtherEnd => {
            std::mem::swap(&mut st.vim.anchor, &mut st.vim.head);
            None
        }
        Act::Select(obj, inner) => {
            select_object(s, st, obj, inner);
            None
        }
        Act::Put { after } => put(s, st, cmd.register, after, n)?,
        Act::Replace(c) => {
            s.one_step(STEP, |s| replace_chars(s, c, n))?;
            None
        }
        Act::ToggleCase => {
            s.one_step(STEP, |s| toggle_case(s, n))?;
            None
        }
        Act::Join => {
            join(s, st, n)?;
            None
        }
        Act::Undo | Act::Redo => {
            undo_or_redo(s, cmd.act == Act::Undo, n)?;
            None
        }
        Act::Repeat => repeat(s, st, cmd.count)?,
        Act::Prompt(kind) => {
            open_prompt(st, kind, cmd, None, typed);
            None
        }
        Act::SetMark(name) => {
            set_mark(s, st, name);
            None
        }
        Act::Record(name) => {
            st.vim.recording = Some((name, Vec::new()));
            None
        }
        Act::Play(name) => play(s, st, name, n)?,
        Act::Scroll { down } => {
            scroll_half(s, st, down);
            None
        }
        Act::ReplaceMode => {
            replace_mode(s, st, typed, n);
            None
        }
        Act::Jump { back } => {
            jump(s, st, back);
            None
        }
        Act::BlockInsert { append } => {
            block_insert(s, st, typed, append)?;
            None
        }
        Act::OtherColumn => {
            other_column(s, st);
            None
        }
        Act::Reselect => {
            reselect(s, st);
            None
        }
    };
    if !keeps_column {
        st.vim.column = None;
    }
    Ok(copied)
}

/// `iw`, `ap`… in visual mode: the selection becomes the object around its head (a whole
/// line's object makes it linewise).
fn select_object(s: &Session, st: &mut State, obj: Object, inner: bool) {
    if let Some(span) = object::span(&s.tab.doc, st.vim.head, obj, inner) {
        st.vim.anchor = span.start;
        st.vim.head = s.tab.doc.prev(span.end).filter(|p| *p >= span.start).unwrap_or(span.start);
        if span.lines {
            st.mode = Mode::VisualLine;
        }
    }
}

/// `ma`: mark `name` where the caret (or the visual head) is, in this tab; the oldest goes past
/// [`MAX_MARKS`].
fn set_mark(s: &Session, st: &mut State, name: char) {
    let at = if st.mode.is_visual() { st.vim.head } else { s.tab.sel.focus };
    if st.vim.marks.len() >= MAX_MARKS {
        st.vim.marks.pop_first();
    }
    st.vim.marks.insert((s.tab.id, name), at);
}

/// `<C-d>`, `<C-u>`: half the view's rows down or up (the caret, or the visual head).
fn scroll_half(s: &mut Session, st: &mut State, down: bool) {
    let rows = if st.view_rows == 0 { DEFAULT_VIEW_ROWS } else { st.view_rows };
    let m = if down { Motion::NextLineStart } else { Motion::PrevLineStart };
    let from = if st.mode.is_visual() { st.vim.head } else { s.tab.sel.focus };
    let cx = Context { count: Some((rows / 2).max(1)), ..Context::default() };
    let at = motion::go(&s.tab.doc, from, m, cx).at;
    if st.mode.is_visual() {
        st.vim.head = at;
    } else {
        s.tab.sel = Selection::caret(at);
    }
}

/// `R`: replace mode, remembered as an insert (for `.` and `<Esc>`'s count).
fn replace_mode(s: &Session, st: &mut State, typed: &[Key], n: usize) {
    st.mode = Mode::Replace;
    st.vim.insert =
        Some(Insert { keys: typed.to_vec(), at: s.tab.sel.focus, count: n, block: None, replaced: Vec::new() });
}

/// `O` in visual block mode: each end takes the other's column.
fn other_column(s: &Session, st: &mut State) {
    let doc = &s.tab.doc;
    let (ac, hc) = (motion::column_of(doc, st.vim.anchor), motion::column_of(doc, st.vim.head));
    st.vim.anchor = motion::at_column(doc, st.vim.anchor.block, hc);
    st.vim.head = motion::at_column(doc, st.vim.head.block, ac);
}

/// `gv`: the last visual selection again, if it was in this tab.
fn reselect(s: &Session, st: &mut State) {
    if let Some((tab, anchor, head, mode)) = st.vim.last_visual
        && tab == s.tab.id
    {
        st.vim.anchor = anchor;
        st.vim.head = head;
        st.mode = mode;
    }
}

/// A move (`w`, `j`, `f`…) `count` times: the caret goes, or the visual selection's head;
/// the column is kept for the next vertical move; a far move is remembered as a jump; in a
/// block, `$` holds the right edge at each line's end.
fn move_by(s: &mut Session, st: &mut State, mv: Move, count: Option<usize>) -> Result<(), CmdError> {
    let from = if st.mode.is_visual() { st.vim.head } else { s.tab.sel.focus };
    let m = resolve(s, st, mv, from, count)?;
    let land = motion::go(&s.tab.doc, from, m, context(st, count, false));
    remember_find(st, m);
    if m.jumps() && !matches!(mv, Move::Row { .. }) && land.at != from {
        remember_jump(s, st, from);
    }
    if st.mode == Mode::VisualBlock {
        if m == Motion::LineEnd {
            st.vim.block_to_end = true;
        } else if !m.keeps_column() && !matches!(mv, Move::Row { .. }) {
            st.vim.block_to_end = false;
        }
    }
    st.vim.column = Some(land.column);
    if st.mode.is_visual() {
        st.vim.head = land.at;
    } else {
        s.tab.sel = Selection::caret(land.at);
    }
    Ok(())
}

/// An operator (`d`, `c`, `y`, `>`…) on its target (a motion, an object, the selection):
/// what it put on the clipboard; `None` when the target spans nothing. `c` goes on into
/// Insert mode.
fn operate_on(
    s: &mut Session,
    st: &mut State,
    op: Op,
    target: Target,
    cmd: Cmd,
    typed: &[Key],
) -> Result<Option<Option<String>>, CmdError> {
    let target = match target {
        Target::Motion(mv) if !st.mode.is_visual() => {
            Target::Motion(Move::Plain(resolve(s, st, mv, s.tab.sel.focus, cmd.count)?))
        }
        other => other,
    };
    let Some(span) = target_span(s, st, op, target, cmd.count) else { return Ok(None) };
    // Visual mode's operators leave the caret where the selection began.
    let origin = if st.mode.is_visual() { st.vim.anchor.min(st.vim.head) } else { s.tab.sel.focus };
    st.mode = Mode::Normal;
    let copied = operate(s, st, op, span, cmd.register, origin)?;
    if op == Op::Change {
        enter_insert(s, st, typed, 1);
    }
    Ok(Some(copied))
}

/// `v`, `V` or Ctrl+V: into that visual mode (from the caret), or out of it when in it.
fn toggle_visual(s: &mut Session, st: &mut State, mode: Mode) {
    if st.mode == mode {
        st.mode = Mode::Normal;
        s.tab.sel = Selection::caret(st.vim.head);
        return;
    }
    if !st.mode.is_visual() {
        st.vim.anchor = s.tab.sel.focus;
        st.vim.head = s.tab.sel.focus;
    }
    if mode == Mode::VisualBlock {
        st.vim.block_to_end = false;
    }
    st.mode = mode;
}

/// `~`: the case of `n` characters from the caret turned, the caret after them (on the line).
fn toggle_case(s: &mut Session, n: usize) -> Result<(), CmdError> {
    let at = s.tab.sel.focus;
    let context = Context { count: Some(n), operator: true, ..Context::default() };
    let end = motion::go(&s.tab.doc, at, Motion::Right, context).at;
    edit::change_case(&mut s.tab.doc, Span::between(at, end, false), Case::Toggle)?;
    s.tab.sel = Selection::caret(Pos::new(at.block, end.off.min(last_char(&s.tab.doc, at.block))));
    Ok(())
}

/// `J`: `n` lines joined from the caret's, or the lines of the visual selection; one step.
fn join(s: &mut Session, st: &mut State, n: usize) -> Result<(), CmdError> {
    let (first, count) = if st.mode.is_visual() {
        let (a, b) = (st.vim.anchor.block.min(st.vim.head.block), st.vim.anchor.block.max(st.vim.head.block));
        st.mode = Mode::Normal;
        (a, b - a + 1)
    } else {
        (s.tab.sel.focus.block, n)
    };
    s.one_step(STEP, |s| {
        let at = edit::join(&mut s.tab.doc, first, count)?;
        s.tab.sel = Selection::caret(at);
        Ok(())
    })
}

/// `u` or Ctrl+R, `n` times, as long as there is a step.
fn undo_or_redo(s: &mut Session, undo: bool, n: usize) -> Result<(), CmdError> {
    for _ in 0..n {
        if !(if undo { s.can_undo() } else { s.can_redo() }) {
            break;
        }
        if undo {
            crate::cmd::edit::undo(s, NoParams {})?;
        } else {
            crate::cmd::edit::redo(s, NoParams {})?;
        }
    }
    Ok(())
}

fn context(st: &State, count: Option<usize>, operator: bool) -> Context {
    Context { count, column: st.vim.column, last_find: st.vim.last_find, operator }
}

fn remember_find(st: &mut State, m: Motion) {
    if let Motion::Find(f) = m {
        st.vim.last_find = Some(f);
    }
}

/// The span an operator acts on.
fn target_span(s: &Session, st: &mut State, op: Op, target: Target, count: Option<usize>) -> Option<Span> {
    let doc = &s.tab.doc;
    if st.mode.is_visual() {
        let (a, h) = (st.vim.anchor, st.vim.head);
        let lines = st.mode == Mode::VisualLine;
        let span = Span::between(a, h, lines);
        return Some(if lines { span } else { Span { end: after_char(doc, span.end), ..span } });
    }
    let caret = s.tab.sel.focus;
    match target {
        Target::Lines => {
            let last = doc.blocks.len().saturating_sub(1);
            let end = caret.block.saturating_add(count.unwrap_or(1).saturating_sub(1)).min(last);
            Some(Span { start: Pos::new(caret.block, 0), end: Pos::new(end, 0), lines: true })
        }
        Target::Object(obj, inner) => object::span(doc, caret, obj, inner),
        Target::Motion(Move::Plain(m)) => {
            remember_find(st, m);
            // `cw` on a word changes to its end, without the blanks after it (`:help cw`).
            let on_word = !matches!(
                motion::class_at(doc, caret, matches!(m, Motion::WordStart { big: true })),
                motion::Class::Blank | motion::Class::EmptyLine
            );
            if op == Op::Change
                && on_word
                && let Motion::WordStart { big } = m
            {
                return Some(change_word(s, caret, big, count.unwrap_or(1)));
            }
            let land = motion::go(doc, caret, m, context(st, count, true));
            if matches!(m, Motion::Find(_) | Motion::RepeatFind { .. }) && land.at == caret {
                return None;
            }
            let span = match m.reach() {
                Reach::Lines => Span::between(caret, land.at, true),
                Reach::Inclusive => {
                    let span = Span::between(caret, land.at, false);
                    Span { end: after_char(doc, span.end), ..span }
                }
                Reach::Exclusive => {
                    let mut end = land.at;
                    // `dw` on a line's last word stops at the line's end (`:help exclusive`).
                    if matches!(m, Motion::WordStart { .. })
                        && end.block > caret.block
                        && end <= first_non_blank(doc, end.block)
                    {
                        end = Pos::new(end.block - 1, line_len(doc, end.block - 1));
                    }
                    Span::between(caret, end, false)
                }
            };
            Some(span)
        }
        // Resolved before (`run`), or a prompt's.
        Target::Motion(_) | Target::Search { .. } => None,
    }
}

/// A jump leaves `from`: `''` goes back to it, and it joins the jump list (`<C-o>`), the
/// places after the one the list was at dropped, as in Vim.
fn remember_jump(s: &Session, st: &mut State, from: Pos) {
    let tab = s.tab.id;
    st.vim.jumped_from = Some((tab, from));
    let v = &mut st.vim;
    v.jumps.truncate(v.jump_at);
    v.jumps.retain(|j| *j != (tab, from));
    v.jumps.push((tab, from));
    if v.jumps.len() > MAX_JUMPS {
        v.jumps.remove(0);
    }
    v.jump_at = v.jumps.len();
}

/// `<C-o>` (`back`) and `<C-i>`: the jump list's place before or after, in this tab. Going
/// back from its end remembers where the caret is first, for `<C-i>` to come back to.
fn jump(s: &mut Session, st: &mut State, back: bool) {
    let tab = s.tab.id;
    let here = s.tab.sel.focus;
    let v = &mut st.vim;
    if back && v.jump_at >= v.jumps.len() {
        v.jumps.retain(|j| *j != (tab, here));
        v.jumps.push((tab, here));
        v.jump_at = v.jumps.len().saturating_sub(1);
    }
    let found = if back {
        (0..v.jump_at.min(v.jumps.len())).rev().find(|i| v.jumps.get(*i).is_some_and(|j| j.0 == tab))
    } else {
        (v.jump_at.saturating_add(1)..v.jumps.len()).find(|i| v.jumps.get(*i).is_some_and(|j| j.0 == tab))
    };
    if let Some(i) = found
        && let Some((_, at)) = v.jumps.get(i).copied()
    {
        v.jump_at = i;
        s.tab.sel = Selection::caret(s.tab.doc.clamp(at));
    }
}

/// The block visual block mode shows.
fn current_block(s: &Session, st: &State) -> block::Block {
    block::Block::between(&s.tab.doc, st.vim.anchor, st.vim.head, st.vim.block_to_end)
}

/// An operator on visual block's block: `y` and `d` take it as a block (put back as one), `c`
/// deletes it and types on each of its lines, `~` `u` `U` change its case.
fn block_operate(
    s: &mut Session,
    st: &mut State,
    op: Op,
    register: Option<char>,
    typed: &[Key],
) -> Result<Option<String>, CmdError> {
    let blk = current_block(s, st);
    st.mode = Mode::Normal;
    let corner = |s: &Session| {
        let text = line(&s.tab.doc, blk.first);
        Pos::new(blk.first, block::offset_at(text, blk.left).unwrap_or(text.len()))
    };
    let taken = Register { text: blk.text(&s.tab.doc), lines: false, block: true };
    let copied = match op {
        Op::Yank => {
            let copied = st.registers.store(register, taken, true);
            s.tab.sel = Selection::caret(corner(s));
            copied
        }
        Op::Delete | Op::Change => {
            let copied = st.registers.store(register, taken, false);
            s.one_step(STEP, |s| {
                let at = blk.delete(&mut s.tab.doc)?;
                s.tab.sel = Selection::caret(at);
                Ok(())
            })?;
            if op == Op::Change {
                enter_insert(s, st, typed, 1);
                if let Some(ins) = st.vim.insert.as_mut() {
                    let lines = blk.first.saturating_add(1)..=blk.last;
                    ins.block = Some(BlockInsert { lines, col: Some(blk.left), pad: false });
                }
            }
            copied
        }
        Op::Case(case) => {
            s.one_step(STEP, |s| {
                blk.map(&mut s.tab.doc, |t| edit::cased(t, case))?;
                s.tab.sel = Selection::caret(corner(s));
                Ok(())
            })?;
            None
        }
        // Indenting acts on the block's lines (`run` sends it the visual way).
        Op::Indent | Op::Unindent => None,
    };
    Ok(copied)
}

/// `r` and a character in visual modes: every character selected becomes it (line breaks stay).
fn replace_selection(s: &mut Session, st: &mut State, c: char) -> Result<(), CmdError> {
    let with = |t: &str| t.chars().map(|x| if x == '\n' { x } else { c }).collect::<String>();
    if st.mode == Mode::VisualBlock {
        let blk = current_block(s, st);
        st.mode = Mode::Normal;
        return s.one_step(STEP, |s| {
            blk.map(&mut s.tab.doc, with)?;
            let text = line(&s.tab.doc, blk.first);
            s.tab.sel = Selection::caret(Pos::new(blk.first, block::offset_at(text, blk.left).unwrap_or(0)));
            Ok(())
        });
    }
    let Some(span) = target_span(s, st, Op::Delete, Target::Lines, None) else { return Ok(()) };
    st.mode = Mode::Normal;
    let (from, to) = if span.lines {
        (Pos::new(span.start.block, 0), Pos::new(span.end.block, line_len(&s.tab.doc, span.end.block)))
    } else {
        (span.start, span.end)
    };
    s.one_step(STEP, |s| {
        let new = with(&s.tab.doc.text_range(from, to)?);
        s.tab.doc.delete_range(from, to)?;
        s.tab.doc.insert_text(from, &new)?;
        s.tab.sel = Selection::caret(from);
        Ok(())
    })
}

/// Visual block's `I` (before the block) and `A` (after it, or after each line's end with `$`):
/// insert mode on the first line, and what is typed goes on the others at `<Esc>`.
fn block_insert(s: &mut Session, st: &mut State, typed: &[Key], append: bool) -> Result<(), CmdError> {
    let blk = current_block(s, st);
    st.mode = Mode::Normal;
    let col = if append { blk.right.map(|r| r.saturating_add(1)) } else { Some(blk.left) };
    s.one_step(STEP, |s| {
        // `A` fills a short first line up to the column, as it does the others.
        if append {
            block::insert_at_column(&mut s.tab.doc, blk.first..=blk.first, col, "", true)?;
        }
        let text = line(&s.tab.doc, blk.first);
        let off = col.and_then(|c| block::offset_at(text, c)).unwrap_or(text.len());
        s.tab.sel = Selection::caret(Pos::new(blk.first, off));
        Ok(())
    })?;
    enter_insert(s, st, typed, 1);
    if let Some(ins) = st.vim.insert.as_mut() {
        ins.block = Some(BlockInsert { lines: blk.first.saturating_add(1)..=blk.last, col, pad: append });
    }
    Ok(())
}

/// The motion `mv` makes from `from`: a mark's place, a search's match, or the motion itself.
fn resolve(s: &Session, st: &mut State, mv: Move, from: Pos, count: Option<usize>) -> Result<Motion, CmdError> {
    match mv {
        Move::Plain(m) => Ok(m),
        Move::Mark { name, exact } => st
            .vim
            .mark(s, name)
            .map(|at| Motion::To { at, lines: !exact })
            .ok_or_else(|| CmdError::Failed(format!("no mark {name}"))),
        Move::Next { reverse } => {
            let last =
                st.vim.last_search.clone().ok_or_else(|| CmdError::Failed("no pattern searched before".into()))?;
            let to = found(s, &last.pattern, from, last.forward != reverse, count);
            // After `:nohlsearch`, `n` shows the matches again.
            if st.vim.highlighted.is_none() {
                st.vim.searched(last);
            }
            to
        }
        Move::Screen(which) => {
            let (top, bottom) = st.screen.lines.ok_or_else(|| CmdError::Failed("no window shows the note".into()))?;
            let off = count.unwrap_or(1).saturating_sub(1);
            let b = match which {
                ScreenLine::Top => top.saturating_add(off).min(bottom),
                ScreenLine::Middle => top + (bottom.saturating_sub(top)) / 2,
                ScreenLine::Bottom => bottom.saturating_sub(off).max(top),
            };
            Ok(Motion::To { at: first_non_blank(&s.tab.doc, b), lines: true })
        }
        Move::Row { down } => {
            // The window's rows hold while the caret is where they were found from; else (and
            // from the command line) the note's lines.
            let row = if down { st.screen.row_down } else { st.screen.row_up };
            let Some(first) = row.filter(|_| st.screen.from == from) else {
                return Ok(if down { Motion::Down } else { Motion::Up });
            };
            let more = count.unwrap_or(1).saturating_sub(1);
            let at = if more == 0 {
                first
            } else {
                let m = if down { Motion::Down } else { Motion::Up };
                motion::go(&s.tab.doc, first, m, Context { count: Some(more), ..Context::default() }).at
            };
            Ok(Motion::To { at, lines: false })
        }
        Move::Word { forward } => {
            let (pattern, start) = pattern::word_under(&s.tab.doc, from)
                .ok_or_else(|| CmdError::Failed("no word under the caret".into()))?;
            st.vim.searched(Search { pattern: pattern.clone(), forward });
            // `#` looks before the word's start: the word itself is no match before the caret.
            found(s, &pattern, if forward { from } else { start }, forward, count)
        }
    }
}

/// The `count`th match of `pattern` from `from`. Matches come round once the note's end is
/// passed: past the first again, the count is taken within that round.
fn found(s: &Session, pattern: &str, from: Pos, forward: bool, count: Option<usize>) -> Result<Motion, CmdError> {
    let re = pattern::compile(pattern).map_err(|e| CmdError::Failed(e.0))?;
    let not_found = || CmdError::Failed(format!("pattern not found: {}", pattern.chars().take(60).collect::<String>()));
    let n = count.unwrap_or(1).max(1);
    let mut round: Vec<Pos> = Vec::new();
    let mut at = from;
    while round.len() < n {
        at = pattern::find(&s.tab.doc, at, &re, forward).ok_or_else(not_found)?;
        if round.first() == Some(&at) {
            break;
        }
        round.push(at);
    }
    let at = round.get((n - 1) % round.len().max(1)).copied().ok_or_else(not_found)?;
    Ok(Motion::To { at, lines: false })
}

/// Open the line at the bottom for `kind`. From visual mode, `:` starts with its lines
/// (`'<,'>`); with a count, with as many lines from the caret's (`.,.+2`).
fn open_prompt(st: &mut State, kind: PromptKind, cmd: Cmd, op: Option<Op>, typed: &[Key]) {
    let text = match (kind, cmd.count) {
        (PromptKind::Ex, _) if st.mode.is_visual() => "'<,'>".to_string(),
        (PromptKind::Ex, Some(n)) if n > 1 => format!(".,.+{}", n - 1),
        _ => String::new(),
    };
    let count = if kind == PromptKind::Ex { None } else { cmd.count };
    st.vim.prompt = Some(Prompt { kind, text, count, register: cmd.register, op, keys: typed.to_vec() });
}

/// A key while the line at the bottom is open: typed into it, Backspace takes back (and
/// closes it when empty), Escape closes it, Enter runs it.
fn prompt_key(s: &mut Session, st: &mut State, key: Key) -> Result<Option<String>, CmdError> {
    let Some(prompt) = st.vim.prompt.as_mut() else { return Ok(None) };
    if key.escapes() {
        st.vim.prompt = None;
        return Ok(None);
    }
    match key {
        Key::Backspace => {
            if prompt.text.pop().is_none() {
                st.vim.prompt = None;
            }
        }
        Key::Char(c) if prompt.text.len().saturating_add(c.len_utf8()) <= ex::MAX_LINE => prompt.text.push(c),
        Key::Enter => {
            if let Some(prompt) = st.vim.prompt.take() {
                return submit(s, st, prompt);
            }
        }
        _ => {}
    }
    Ok(None)
}

/// Enter on the line at the bottom: the search moves (or ends its operator), the command line
/// runs.
fn submit(s: &mut Session, st: &mut State, prompt: Prompt) -> Result<Option<String>, CmdError> {
    match prompt.kind {
        PromptKind::Ex => {
            st.mode = Mode::Normal;
            st.vim.last_ex = prompt.text.clone();
            ex::run(s, st, &prompt.text)?;
            Ok(None)
        }
        PromptKind::Search { forward } => {
            let pattern = if prompt.text.is_empty() {
                st.vim
                    .last_search
                    .as_ref()
                    .map(|l| l.pattern.clone())
                    .ok_or_else(|| CmdError::Failed("no pattern searched before".into()))?
            } else {
                prompt.text.clone()
            };
            pattern::compile(&pattern).map_err(|e| CmdError::Failed(e.0))?;
            st.vim.searched(Search { pattern, forward });
            let next = Move::Next { reverse: false };
            let act = match prompt.op {
                Some(op) => Act::Operate(op, Target::Motion(next)),
                None => Act::Move(next),
            };
            let mut typed = prompt.keys;
            typed.extend(prompt.text.chars().map(Key::Char));
            typed.push(Key::Enter);
            run(s, st, Cmd { register: prompt.register, count: prompt.count, act }, &typed)
        }
    }
}

/// While a macro is recorded (`qa`), each key of normal and visual modes goes into it, until
/// `q` stops it there. Whether the key was that `q`.
fn record_key(st: &mut State, key: Key) -> bool {
    if st.vim.playing > 0 || st.vim.replaying {
        return false;
    }
    let idle = st.pending.is_empty() && st.vim.prompt.is_none();
    let Some((name, keys)) = st.vim.recording.as_mut() else { return false };
    if key == Key::Char('q') && idle {
        let (name, text) = (*name, keys::notation(keys));
        st.vim.recording = None;
        st.registers.record(name, text);
        return true;
    }
    if keys.len() < keys::MAX_KEYS {
        keys.push(key);
    }
    false
}

/// `@a`: the keys register `a` holds, pressed again `n` times; `@@` the last macro again, `@:`
/// the last command line.
fn play(s: &mut Session, st: &mut State, name: char, n: usize) -> Result<Option<String>, CmdError> {
    let name = if name == '@' {
        st.vim.last_macro.ok_or_else(|| CmdError::Failed("no macro played before".into()))?
    } else {
        name
    };
    st.vim.last_macro = Some(name);
    if name == ':' {
        let line = st.vim.last_ex.clone();
        if line.is_empty() {
            return Err(CmdError::Failed("no command line before".into()));
        }
        for _ in 0..n {
            st.vim.budget =
                st.vim.budget.checked_sub(1).ok_or_else(|| CmdError::Failed("too many commands at once".into()))?;
            ex::run(s, st, &line)?;
        }
        return Ok(None);
    }
    let text = st.registers.get(Some(name), &s.clipboard).text;
    let keys = keys::parse(&text).map_err(|e| CmdError::Failed(format!("register {name}: {e}")))?;
    if st.vim.playing >= MAX_PLAY_DEPTH {
        return Err(CmdError::Failed(format!("macros call each other more than {MAX_PLAY_DEPTH} deep")));
    }
    st.vim.playing += 1;
    let mut copied = None;
    let mut outcome = Ok(());
    for _ in 0..n {
        match feed(s, st, &keys) {
            Ok(p) => copied = p.copied.or(copied),
            Err(e) => {
                outcome = Err(e);
                break;
            }
        }
    }
    st.vim.playing -= 1;
    outcome.map(|()| copied)
}

/// `cw`: from the caret to the end of the `count`th word (the caret on a word's last
/// character changes that character).
fn change_word(s: &Session, caret: Pos, big: bool, count: usize) -> Span {
    let doc = &s.tab.doc;
    let class = motion::class_at(doc, caret, big);
    let next_same = doc.next(caret).filter(|n| n.block == caret.block && motion::class_at(doc, *n, big) == class);
    let mut end = if next_same.is_some() {
        motion::go(doc, caret, Motion::WordEnd { big }, Context::default()).at
    } else {
        caret
    };
    if count > 1 {
        end =
            motion::go(doc, end, Motion::WordEnd { big }, Context { count: Some(count - 1), ..Context::default() }).at;
    }
    Span { start: caret, end: after_char(doc, end), lines: false }
}

/// Do `op` on `span`, the caret at `caret` before. Answers text put on the clipboard.
fn operate(
    s: &mut Session,
    st: &mut State,
    op: Op,
    span: Span,
    register: Option<char>,
    caret: Pos,
) -> Result<Option<String>, CmdError> {
    let taken = edit::text_of(&s.tab.doc, span)?;
    match op {
        Op::Yank => {
            let copied = st.registers.store(register, taken, true);
            let at = if span.lines {
                if caret.block == span.start.block {
                    caret
                } else {
                    motion::at_column(&s.tab.doc, span.start.block, motion::column_of(&s.tab.doc, caret))
                }
            } else {
                span.start
            };
            s.tab.sel = Selection::caret(at);
            Ok(copied)
        }
        Op::Delete | Op::Change => {
            let copied = st.registers.store(register, taken, false);
            s.one_step(STEP, |s| {
                let at = if op == Op::Change && span.lines {
                    edit::clear_lines(&mut s.tab.doc, span)?
                } else {
                    edit::delete(&mut s.tab.doc, span)?
                };
                s.tab.sel = Selection::caret(at);
                Ok(())
            })?;
            Ok(copied)
        }
        Op::Indent | Op::Unindent => {
            let (first, last) = (span.start.block, span.end.block);
            let blank = (first..=last).all(|b| line(&s.tab.doc, b).trim().is_empty());
            if !blank {
                s.one_step(STEP, |s| {
                    s.tab.sel =
                        Selection { anchor: Pos::new(first, 0), focus: Pos::new(last, line_len(&s.tab.doc, last)) };
                    s.run(if op == Op::Indent { "edit.indent" } else { "edit.unindent" }, &json!({}))?;
                    s.tab.sel = Selection::caret(first_non_blank(&s.tab.doc, first));
                    Ok(())
                })?;
            }
            Ok(None)
        }
        Op::Case(case) => {
            s.one_step(STEP, |s| {
                let at = edit::change_case(&mut s.tab.doc, span, case)?;
                s.tab.sel = Selection::caret(at);
                Ok(())
            })?;
            Ok(None)
        }
    }
}

/// Put the caret where `entry` types, opening a line for `o` and `O` (with the line's indent).
fn open_for(s: &mut Session, entry: Entry) -> Result<(), CmdError> {
    let doc = &s.tab.doc;
    let p = s.tab.sel.focus;
    let text = line(doc, p.block);
    let indent: String = text.chars().take_while(|c| c.is_whitespace()).collect();
    let at = match entry {
        Entry::Before => p,
        Entry::After => after_char(doc, p),
        Entry::LineStart => {
            let fnb = first_non_blank(doc, p.block);
            if text.trim().is_empty() { Pos::new(p.block, line_len(doc, p.block)) } else { fnb }
        }
        Entry::LineEnd => Pos::new(p.block, line_len(doc, p.block)),
        Entry::Below => {
            let end = Pos::new(p.block, line_len(doc, p.block));
            s.tab.doc.insert_text(end, &format!("\n{indent}"))?
        }
        Entry::Above => {
            s.tab.doc.insert_text(Pos::new(p.block, 0), &format!("{indent}\n"))?;
            Pos::new(p.block, indent.len())
        }
    };
    s.tab.sel = Selection::caret(at);
    Ok(())
}

fn enter_insert(s: &Session, st: &mut State, typed: &[Key], count: usize) {
    st.mode = Mode::Insert;
    st.vim.insert =
        Some(Insert { keys: typed.to_vec(), at: s.tab.sel.focus, count, block: None, replaced: Vec::new() });
}

/// `p`, `P`; in visual mode, the selection is replaced (and goes to the unnamed register).
fn put(
    s: &mut Session,
    st: &mut State,
    register: Option<char>,
    after: bool,
    n: usize,
) -> Result<Option<String>, CmdError> {
    let reg: Register = st.registers.get(register, &s.clipboard);
    if reg.text.is_empty() && !reg.lines {
        if st.mode.is_visual() {
            st.mode = Mode::Normal;
        }
        return Ok(None);
    }
    if st.mode == Mode::VisualBlock {
        // The block goes, the register comes at its corner (as a block if it is one).
        let blk = current_block(s, st);
        st.mode = Mode::Normal;
        let taken = Register { text: blk.text(&s.tab.doc), lines: false, block: true };
        s.one_step(STEP, |s| {
            let corner = blk.delete(&mut s.tab.doc)?;
            let at = if reg.block {
                block::put(&mut s.tab.doc, blk.first, blk.left, &reg.text)?
            } else {
                s.tab.doc.insert_text(corner, &reg.text)?;
                corner
            };
            s.tab.sel = Selection::caret(at);
            Ok(())
        })?;
        st.registers.store(None, taken, false);
        return Ok(None);
    }
    if st.mode.is_visual() {
        let Some(span) = target_span(s, st, Op::Delete, Target::Lines, None) else { return Ok(None) };
        st.mode = Mode::Normal;
        let taken = edit::text_of(&s.tab.doc, span)?;
        s.one_step(STEP, |s| {
            // The selection's text goes (its lines' text, whole, for visual line mode), the
            // register's comes in its place.
            let (from, to) = if span.lines {
                (Pos::new(span.start.block, 0), Pos::new(span.end.block, line_len(&s.tab.doc, span.end.block)))
            } else {
                (span.start, span.end)
            };
            let at = s.tab.doc.delete_range(from, to)?;
            let end = s.tab.doc.insert_text(at, &reg.text)?;
            s.tab.sel = Selection::caret(s.tab.doc.prev(end).filter(|p| *p >= at).unwrap_or(at));
            Ok(())
        })?;
        st.registers.store(None, taken, false);
        return Ok(None);
    }
    s.one_step(STEP, |s| {
        let caret = s.tab.sel.focus;
        let at = if reg.block {
            // A block goes back as a block, at the caret's column (after it for `p`).
            let col = motion::column_of(&s.tab.doc, caret)
                + usize::from(after && motion::char_at(&s.tab.doc, caret).is_some());
            block::put(&mut s.tab.doc, caret.block, col, &reg.text)?
        } else {
            edit::put(&mut s.tab.doc, caret, &reg, after, n)?
        };
        s.tab.sel = Selection::caret(at);
        Ok(())
    })?;
    Ok(None)
}

/// `r`: the `n` characters from the caret become `c` (nothing when the line has fewer);
/// `r<CR>` breaks the line there instead.
fn replace_chars(s: &mut Session, c: char, n: usize) -> Result<(), CmdError> {
    let at = s.tab.sel.focus;
    let rest = line(&s.tab.doc, at.block).get(at.off..).unwrap_or("");
    if rest.chars().count() < n {
        return Ok(());
    }
    let len: usize = rest.chars().take(n).map(char::len_utf8).sum();
    s.tab.doc.delete_range(at, Pos::new(at.block, at.off + len))?;
    if c == '\n' {
        let end = s.tab.doc.insert_text(at, "\n")?;
        s.tab.sel = Selection::caret(end);
        return Ok(());
    }
    let end = s.tab.doc.insert_text(at, &c.to_string().repeat(n))?;
    s.tab.sel = Selection::caret(s.tab.doc.prev(end).unwrap_or(at));
    Ok(())
}

/// `.`: the last change's keys again (a count replaces the one it had).
fn repeat(s: &mut Session, st: &mut State, new_count: Option<usize>) -> Result<Option<String>, CmdError> {
    let mut keys = st.vim.last_change.clone();
    if keys.is_empty() {
        return Ok(None);
    }
    if let Some(n) = new_count {
        // Drop the count the change was typed with (after its register, if any).
        let start = if keys.first() == Some(&Key::Char('"')) { 2 } else { 0 };
        let mut end = start;
        let _ = count(&keys, &mut end);
        keys.splice(start..end, n.to_string().chars().map(Key::Char));
    }
    st.vim.replaying = true;
    let done = feed(s, st, &keys);
    st.vim.replaying = false;
    done.map(|p| p.copied)
}

/// The line being typed at the bottom, with its leader (`/foo`, `:s/a/b/`).
pub fn prompt(st: &State) -> Option<String> {
    st.vim.prompt.as_ref().map(|p| {
        let leader = match p.kind {
            PromptKind::Search { forward: true } => '/',
            PromptKind::Search { forward: false } => '?',
            PromptKind::Ex => ':',
        };
        format!("{leader}{}", p.text)
    })
}

/// The register a macro is being recorded into.
pub fn recording(st: &State) -> Option<char> {
    st.vim.recording.as_ref().map(|r| r.0)
}

/// The state `keys.press` answers: the mode, the keys still waiting, the line at the bottom,
/// the macro being recorded.
pub fn status(st: &State) -> Value {
    json!({
        "mode": st.mode,
        "pending": keys::notation(&st.pending),
        "prompt": prompt(st),
        "recording": recording(st).map(String::from),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_read_from_their_keys() {
        let k = |s: &str| keys::parse(s).unwrap();
        let normal = |s: &str| parse(&k(s), Mode::Normal);
        let cmd = |register, count, act| Parsed::Done(Cmd { register, count, act });
        assert_eq!(normal("d"), Parsed::More);
        assert_eq!(normal("d2"), Parsed::More);
        assert_eq!(
            normal("2d3w"),
            cmd(None, Some(6), Act::Operate(Op::Delete, Target::Motion(Move::Plain(Motion::WordStart { big: false }))))
        );
        assert_eq!(normal("\"add"), cmd(Some('a'), None, Act::Operate(Op::Delete, Target::Lines)));
        assert_eq!(normal("g~~"), cmd(None, None, Act::Operate(Op::Case(Case::Toggle), Target::Lines)));
        assert_eq!(normal("gUgU"), cmd(None, None, Act::Operate(Op::Case(Case::Upper), Target::Lines)));
        assert_eq!(
            normal("ci("),
            cmd(None, None, Act::Operate(Op::Change, Target::Object(Object::Bracket { open: '(', close: ')' }, true)))
        );
        assert_eq!(normal("ci"), Parsed::More);
        assert_eq!(normal("ciz"), Parsed::Bad);
        assert_eq!(
            normal("dfx"),
            cmd(
                None,
                None,
                Act::Operate(
                    Op::Delete,
                    Target::Motion(Move::Plain(Motion::Find(Find { ch: 'x', forward: true, till: false })))
                )
            )
        );
        assert_eq!(normal("0"), cmd(None, None, Act::Move(Move::Plain(Motion::LineStart))));
        assert_eq!(normal("10j"), cmd(None, Some(10), Act::Move(Move::Plain(Motion::Down))));
        assert_eq!(
            normal("99999999999x"),
            cmd(None, Some(MAX_COUNT), Act::Operate(Op::Delete, Target::Motion(Move::Plain(Motion::Right))))
        );
        assert_eq!(normal("gg"), cmd(None, None, Act::Move(Move::Plain(Motion::FirstLine))));
        assert_eq!(normal("gq"), Parsed::Bad);
        assert_eq!(normal("Q"), Parsed::Bad);
        assert_eq!(normal("d<Esc>"), Parsed::Bad);
        assert_eq!(normal("r"), Parsed::More);
        assert_eq!(normal("3rx"), cmd(None, Some(3), Act::Replace('x')));
        assert_eq!(parse(&k("iw"), Mode::Visual), cmd(None, None, Act::Select(Object::Word { big: false }, true)));
        assert_eq!(parse(&k("d"), Mode::Visual), cmd(None, None, Act::Operate(Op::Delete, Target::Lines)));
    }
}
