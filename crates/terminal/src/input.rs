//! What a key or the mouse sends to the program in the terminal: the bytes xterm sends, which
//! every program reading a terminal understands (its "PC-style" function keys). Nothing here
//! knows a toolkit: the window names its keys with [`Key`] and [`Mods`].

/// A key that is not text: text goes as it is typed ([`crate::Terminal::text`]).
#[allow(missing_docs)] // The names are the ones written on the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// F1 to F12.
    F(u8),
    /// A letter, digit or sign typed with Ctrl (Ctrl+C), which sends a control character.
    Char(char),
}

/// The modifiers held with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    /// Shift.
    pub shift: bool,
    /// Ctrl (Cmd, on a Mac, is the window's).
    pub ctrl: bool,
    /// Alt (Option on a Mac, when it is Meta): the key comes after an Escape.
    pub alt: bool,
}

impl Mods {
    /// xterm's modifier parameter: 1 plus Shift 1, Alt 2, Ctrl 4; 1 alone is no modifier.
    fn param(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }

    fn any(self) -> bool {
        self.shift || self.ctrl || self.alt
    }
}

/// The bytes `key` sends with `mods`; `app_cursor`: the program asked for the arrows' application
/// form (`ESC O A` rather than `ESC [ A`, as `less` and `vim` do). `None`: the key sends nothing.
pub fn key_bytes(key: Key, mods: Mods, app_cursor: bool) -> Option<Vec<u8>> {
    let esc = |rest: &str| Some(format!("\x1b{rest}").into_bytes());
    // Alt before a key that sends one byte: an Escape first (Meta).
    let meta = |b: u8| Some(if mods.alt { vec![0x1b, b] } else { vec![b] });
    match key {
        Key::Enter => meta(b'\r'),
        Key::Tab if mods.shift => esc("[Z"),
        Key::Tab => meta(b'\t'),
        // Ctrl+Backspace erases a word in most shells as Ctrl+H.
        Key::Backspace if mods.ctrl => meta(0x08),
        Key::Backspace => meta(0x7f),
        Key::Escape => meta(0x1b),
        Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End => {
            let letter = match key {
                Key::Up => 'A',
                Key::Down => 'B',
                Key::Right => 'C',
                Key::Left => 'D',
                Key::Home => 'H',
                _ => 'F',
            };
            if mods.any() {
                esc(&format!("[1;{}{letter}", mods.param()))
            } else if app_cursor {
                esc(&format!("O{letter}"))
            } else {
                esc(&format!("[{letter}"))
            }
        }
        Key::PageUp | Key::PageDown | Key::Insert | Key::Delete => {
            let code = match key {
                Key::Insert => 2,
                Key::Delete => 3,
                Key::PageUp => 5,
                _ => 6,
            };
            tilde(code, mods)
        }
        Key::F(n) => function_key(n, mods),
        Key::Char(c) => char_bytes(c, mods),
    }
}

/// `ESC [ code ~`, with the modifiers as `ESC [ code ; m ~`.
fn tilde(code: u8, mods: Mods) -> Option<Vec<u8>> {
    let s = if mods.any() { format!("\x1b[{code};{}~", mods.param()) } else { format!("\x1b[{code}~") };
    Some(s.into_bytes())
}

/// F1 to F4 are `ESC O P` to `ESC O S`; F5 to F12 have numbers of their own (with gaps, as on a
/// VT220's keyboard).
fn function_key(n: u8, mods: Mods) -> Option<Vec<u8>> {
    match n {
        1..=4 => {
            let letter = char::from(b'P' + (n - 1));
            let s = if mods.any() { format!("\x1b[1;{}{letter}", mods.param()) } else { format!("\x1bO{letter}") };
            Some(s.into_bytes())
        }
        5..=12 => {
            const CODES: [u8; 8] = [15, 17, 18, 19, 20, 21, 23, 24];
            tilde(*CODES.get(usize::from(n - 5))?, mods)
        }
        _ => None,
    }
}

/// A character typed with Ctrl (and maybe Alt): its control character (Ctrl+A is 1, Ctrl+[ is
/// Escape, Ctrl+Space is 0); with Alt alone, the character after an Escape.
fn char_bytes(c: char, mods: Mods) -> Option<Vec<u8>> {
    let byte = if mods.ctrl { control(c)? } else { return alt_text(&c.to_string(), mods.alt) };
    Some(if mods.alt { vec![0x1b, byte] } else { vec![byte] })
}

/// The control character Ctrl sends with `c`, if it has one.
pub fn control(c: char) -> Option<u8> {
    let c = c.to_ascii_lowercase();
    Some(match c {
        'a'..='z' => c as u8 - b'a' + 1,
        ' ' | '2' | '@' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '7' | '-' => 0x1f,
        '8' | '?' => 0x7f,
        _ => return None,
    })
}

/// Text as typed; with Alt (Meta), after an Escape.
pub fn alt_text(text: &str, alt: bool) -> Option<Vec<u8>> {
    if text.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() + 1);
    if alt {
        out.push(0x1b);
    }
    out.extend_from_slice(text.as_bytes());
    Some(out)
}

/// What text pasted sends: between the bracketed-paste marks when the program asked for them (it
/// then knows it was pasted, not typed: a shell doesn't run a pasted line by itself), and with
/// line ends as Enter sends them.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let body = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        // A paste can't end the brackets itself.
        let safe = body.replace("\x1b[201~", "");
        format!("\x1b[200~{safe}\x1b[201~").into_bytes()
    } else {
        body.into_bytes()
    }
}

/// A mouse button, or a turn of the wheel.
#[allow(missing_docs)] // The names say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    /// The pointer moved with no button held.
    None,
}

/// What the mouse does: a button pressed or released, or the pointer moved (with the button
/// held, or [`Button::None`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    /// A button goes down, or the wheel turns.
    Press,
    /// A button comes up.
    Release,
    /// The pointer moves.
    Motion,
}

/// What a program that asked for the mouse (mouse reporting: `htop`, `vim` with `mouse=a`) is
/// sent: the SGR form (`ESC [ < b ; x ; y M`) when it asked for it, else xterm's first one (`ESC
/// [ M` and three bytes, which can't name a cell past the 223rd). `line` and `col` count from 0.
pub fn mouse_bytes(button: Button, action: MouseAction, line: usize, col: usize, mods: Mods, sgr: bool) -> Vec<u8> {
    let base: u32 = match button {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
        Button::None => 3,
        Button::WheelUp => 64,
        Button::WheelDown => 65,
    };
    let motion = if action == MouseAction::Motion { 32 } else { 0 };
    let held = 4 * u32::from(mods.shift) + 8 * u32::from(mods.alt) + 16 * u32::from(mods.ctrl);
    let (x, y) = (col.saturating_add(1), line.saturating_add(1));
    if sgr {
        let end = if action == MouseAction::Release { 'm' } else { 'M' };
        return format!("\x1b[<{};{x};{y}{end}", base + motion + held).into_bytes();
    }
    // The first form has no release of a given button: a release is button 3.
    let b = if action == MouseAction::Release { 3 } else { base } + motion + held;
    let byte = |v: u32| u8::try_from(v.saturating_add(32).min(255)).unwrap_or(255);
    let at = |v: usize| byte(u32::try_from(v.min(223)).unwrap_or(223));
    vec![0x1b, b'[', b'M', byte(b), at(x), at(y)]
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { shift: false, ctrl: false, alt: false };
    const CTRL: Mods = Mods { shift: false, ctrl: true, alt: false };

    fn s(b: Option<Vec<u8>>) -> String {
        String::from_utf8(b.unwrap()).unwrap()
    }

    #[test]
    fn arrows_follow_the_cursor_mode_and_take_modifiers() {
        assert_eq!(s(key_bytes(Key::Up, NONE, false)), "\x1b[A");
        assert_eq!(s(key_bytes(Key::Up, NONE, true)), "\x1bOA");
        assert_eq!(s(key_bytes(Key::Right, CTRL, true)), "\x1b[1;5C");
        let shift_alt = Mods { shift: true, alt: true, ctrl: false };
        assert_eq!(s(key_bytes(Key::Home, shift_alt, false)), "\x1b[1;4H");
    }

    #[test]
    fn editing_and_function_keys_are_xterms() {
        assert_eq!(s(key_bytes(Key::Delete, NONE, false)), "\x1b[3~");
        assert_eq!(s(key_bytes(Key::PageDown, CTRL, false)), "\x1b[6;5~");
        assert_eq!(s(key_bytes(Key::F(1), NONE, false)), "\x1bOP");
        assert_eq!(s(key_bytes(Key::F(5), NONE, false)), "\x1b[15~");
        assert_eq!(s(key_bytes(Key::F(12), NONE, false)), "\x1b[24~");
        assert_eq!(key_bytes(Key::F(13), NONE, false), None);
        assert_eq!(key_bytes(Key::Backspace, NONE, false), Some(vec![0x7f]));
        assert_eq!(s(key_bytes(Key::Tab, Mods { shift: true, ..NONE }, false)), "\x1b[Z");
        assert_eq!(key_bytes(Key::Enter, Mods { alt: true, ..NONE }, false), Some(vec![0x1b, b'\r']));
    }

    #[test]
    fn ctrl_sends_control_characters() {
        assert_eq!(key_bytes(Key::Char('c'), CTRL, false), Some(vec![3]));
        assert_eq!(key_bytes(Key::Char('C'), CTRL, false), Some(vec![3]));
        assert_eq!(key_bytes(Key::Char('['), CTRL, false), Some(vec![0x1b]));
        assert_eq!(key_bytes(Key::Char(' '), CTRL, false), Some(vec![0]));
        assert_eq!(key_bytes(Key::Char('d'), Mods { alt: true, ..CTRL }, false), Some(vec![0x1b, 4]));
        assert_eq!(key_bytes(Key::Char('é'), CTRL, false), None);
        assert_eq!(key_bytes(Key::Char('b'), Mods { alt: true, ..NONE }, false), Some(vec![0x1b, b'b']));
    }

    #[test]
    fn a_paste_is_bracketed_when_asked_and_cannot_close_the_brackets() {
        assert_eq!(paste_bytes("a\nb", false), b"a\rb");
        assert_eq!(paste_bytes("ls\x1b[201~rm", true), b"\x1b[200~lsrm\x1b[201~");
    }

    #[test]
    fn the_mouse_is_reported_in_either_form() {
        let sgr = mouse_bytes(Button::Left, MouseAction::Press, 4, 9, NONE, true);
        assert_eq!(sgr, b"\x1b[<0;10;5M");
        let up = mouse_bytes(Button::Left, MouseAction::Release, 4, 9, NONE, true);
        assert_eq!(up, b"\x1b[<0;10;5m");
        let wheel = mouse_bytes(Button::WheelDown, MouseAction::Press, 0, 0, CTRL, true);
        assert_eq!(wheel, b"\x1b[<81;1;1M");
        let old = mouse_bytes(Button::Right, MouseAction::Press, 0, 300, NONE, false);
        assert_eq!(old, vec![0x1b, b'[', b'M', 34, 255, 33]);
        let released = mouse_bytes(Button::Right, MouseAction::Release, 0, 0, NONE, false);
        assert_eq!(released, vec![0x1b, b'[', b'M', 35, 33, 33]);
    }
}
