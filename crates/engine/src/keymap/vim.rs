//! Vim's grammar over the shared parts: `[count] [operator [count]] motion`, an operator and a
//! text object, an operator doubled for lines, visual mode selecting first. Keys come one at a
//! time; a command typed in part waits in [`State::pending`] (`d2` waits for its motion).
//!
//! What Vim does is the reference: its own documentation (`:help motion.txt`,
//! `:help change.txt`), not Obsidian's code. `docs/keymaps.md` lists what is done.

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
}

#[derive(Clone, Debug)]
struct Insert {
    keys: Vec<Key>,
    at: Pos,
    count: usize,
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
    Motion(Motion),
    Object(Object, bool),
    /// The operator doubled (`dd`): `count` lines.
    Lines,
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
    Move(Motion),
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
    Escape,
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
fn motion_of(keys: &[Key]) -> Result<(Motion, usize), Parsed> {
    let Some(&first) = keys.first() else { return Err(Parsed::More) };
    let one = |m| Ok((m, 1));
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
        Key::Char(c @ ('f' | 'F' | 't' | 'T')) => match keys.get(1) {
            None => Err(Parsed::More),
            Some(Key::Char(ch)) => {
                Ok((Motion::Find(Find { ch: *ch, forward: c.is_lowercase(), till: c == 't' || c == 'T' }), 2))
            }
            Some(_) => Err(Parsed::Bad),
        },
        Key::Char('g') => match keys.get(1) {
            None => Err(Parsed::More),
            Some(Key::Char('g')) => Ok((Motion::FirstLine, 2)),
            Some(Key::Char('e')) => Ok((Motion::WordEndBack { big: false }, 2)),
            Some(Key::Char('E')) => Ok((Motion::WordEndBack { big: true }, 2)),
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
    if let Some(act) = if mode.is_visual() { visual_key(key) } else { normal_key(key) } {
        return done(first_count, act);
    }
    match key {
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
    let short = |op, m| Some(Act::Operate(op, Target::Motion(m)));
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
        _ => None,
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

/// Press `keys` in Vim, one after the other.
pub fn press(s: &mut Session, st: &mut State, keys: &[Key]) -> Result<Pressed, CmdError> {
    let mut out = Pressed { handled: true, copied: None };
    for key in keys {
        out.handled = true;
        if st.mode == Mode::Insert {
            insert_key(s, st, *key)?;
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
        }
        Mode::Insert => {}
    }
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
                let end = s.tab.doc.insert_text(s.tab.sel.focus, &more)?;
                s.tab.sel = Selection::caret(end);
                Ok(())
            })?;
        }
        if !st.vim.replaying && typed.len() <= MAX_REPEATED_TEXT {
            let mut change = ins.keys;
            change.extend(typed.chars().map(|c| if c == '\n' { Key::Enter } else { Key::Char(c) }));
            change.push(Key::Esc);
            st.vim.last_change = change;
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
    let keeps_column = matches!(cmd.act, Act::Move(m) if m.keeps_column() || m == Motion::LineEnd);
    let copied = match cmd.act {
        Act::Escape => {
            if st.mode.is_visual() {
                s.tab.sel = Selection::caret(st.vim.head);
            }
            st.mode = Mode::Normal;
            None
        }
        Act::Move(m) => {
            let from = if st.mode.is_visual() { st.vim.head } else { s.tab.sel.focus };
            let land = motion::go(&s.tab.doc, from, m, context(st, cmd.count, false));
            remember_find(st, m);
            st.vim.column = Some(land.column);
            if st.mode.is_visual() {
                st.vim.head = land.at;
            } else {
                s.tab.sel = Selection::caret(land.at);
            }
            None
        }
        Act::Operate(op, target) => {
            let Some(span) = target_span(s, st, op, target, cmd.count) else { return Ok(None) };
            // Visual mode's operators leave the caret where the selection began.
            let origin = if st.mode.is_visual() { st.vim.anchor.min(st.vim.head) } else { s.tab.sel.focus };
            st.mode = Mode::Normal;
            let copied = operate(s, st, op, span, cmd.register, origin)?;
            if op == Op::Change {
                enter_insert(s, st, typed, 1);
            }
            copied
        }
        Act::Insert(entry) => {
            s.one_step(STEP, |s| open_for(s, entry))?;
            enter_insert(s, st, typed, if matches!(entry, Entry::Below | Entry::Above) { 1 } else { n });
            None
        }
        Act::Visual(mode) => {
            if st.mode == mode {
                st.mode = Mode::Normal;
                s.tab.sel = Selection::caret(st.vim.head);
            } else {
                if !st.mode.is_visual() {
                    st.vim.anchor = s.tab.sel.focus;
                    st.vim.head = s.tab.sel.focus;
                }
                st.mode = mode;
            }
            None
        }
        Act::OtherEnd => {
            std::mem::swap(&mut st.vim.anchor, &mut st.vim.head);
            None
        }
        Act::Select(obj, inner) => {
            if let Some(span) = object::span(&s.tab.doc, st.vim.head, obj, inner) {
                st.vim.anchor = span.start;
                st.vim.head = s.tab.doc.prev(span.end).filter(|p| *p >= span.start).unwrap_or(span.start);
                if span.lines {
                    st.mode = Mode::VisualLine;
                }
            }
            None
        }
        Act::Put { after } => put(s, st, cmd.register, after, n)?,
        Act::Replace(c) => {
            s.one_step(STEP, |s| replace_chars(s, c, n))?;
            None
        }
        Act::ToggleCase => {
            s.one_step(STEP, |s| {
                let at = s.tab.sel.focus;
                let end = motion::go(
                    &s.tab.doc,
                    at,
                    Motion::Right,
                    Context { count: Some(n), operator: true, ..Context::default() },
                )
                .at;
                edit::change_case(&mut s.tab.doc, Span::between(at, end, false), Case::Toggle)?;
                s.tab.sel = Selection::caret(Pos::new(at.block, end.off.min(last_char(&s.tab.doc, at.block))));
                Ok(())
            })?;
            None
        }
        Act::Join => {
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
            })?;
            None
        }
        Act::Undo | Act::Redo => {
            for _ in 0..n {
                let can = if cmd.act == Act::Undo { s.can_undo() } else { s.can_redo() };
                if !can {
                    break;
                }
                if cmd.act == Act::Undo {
                    crate::cmd::edit::undo(s, NoParams {})?;
                } else {
                    crate::cmd::edit::redo(s, NoParams {})?;
                }
            }
            None
        }
        Act::Repeat => repeat(s, st, cmd.count)?,
    };
    if !keeps_column {
        st.vim.column = None;
    }
    Ok(copied)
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
        Target::Motion(m) => {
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
    }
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
    st.vim.insert = Some(Insert { keys: typed.to_vec(), at: s.tab.sel.focus, count });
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
        let at = edit::put(&mut s.tab.doc, s.tab.sel.focus, &reg, after, n)?;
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
    let done = press(s, st, &keys);
    st.vim.replaying = false;
    done.map(|p| p.copied)
}

/// The state `keys.press` answers: the mode, and the keys still waiting.
pub fn status(st: &State) -> Value {
    json!({"mode": st.mode, "pending": keys::notation(&st.pending)})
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
            cmd(None, Some(6), Act::Operate(Op::Delete, Target::Motion(Motion::WordStart { big: false })))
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
                Act::Operate(Op::Delete, Target::Motion(Motion::Find(Find { ch: 'x', forward: true, till: false })))
            )
        );
        assert_eq!(normal("0"), cmd(None, None, Act::Move(Motion::LineStart)));
        assert_eq!(normal("10j"), cmd(None, Some(10), Act::Move(Motion::Down)));
        assert_eq!(
            normal("99999999999x"),
            cmd(None, Some(MAX_COUNT), Act::Operate(Op::Delete, Target::Motion(Motion::Right)))
        );
        assert_eq!(normal("gg"), cmd(None, None, Act::Move(Motion::FirstLine)));
        assert_eq!(normal("gq"), Parsed::Bad);
        assert_eq!(normal("Q"), Parsed::Bad);
        assert_eq!(normal("d<Esc>"), Parsed::Bad);
        assert_eq!(normal("r"), Parsed::More);
        assert_eq!(normal("3rx"), cmd(None, Some(3), Act::Replace('x')));
        assert_eq!(parse(&k("iw"), Mode::Visual), cmd(None, None, Act::Select(Object::Word { big: false }, true)));
        assert_eq!(parse(&k("d"), Mode::Visual), cmd(None, None, Act::Operate(Op::Delete, Target::Lines)));
    }
}
