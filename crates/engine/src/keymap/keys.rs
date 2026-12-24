//! Keys, in Vim's notation: a character stands for itself, a named key goes between angle
//! brackets (`<Esc>`, `<CR>`, `<BS>`, `<Left>`), Control is `<C-r>`, and `<lt>` is `<`.
//! The notation is the one people already write in a `.vimrc`, and it is plain text: the
//! command line and agents press keys with it (`keys.press {"keys": "d2w"}`).

use std::fmt;

/// The most keys one `keys.press` takes.
pub const MAX_KEYS: usize = 4096;

/// A key pressed.
#[allow(missing_docs)] // The names are the ones written on the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A character typed (`d`, `$`, `D`, `é`).
    Char(char),
    /// A character typed with Control held (`<C-r>`), lower case.
    Ctrl(char),
    Esc,
    Enter,
    Backspace,
    Delete,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

impl Key {
    /// Whether this key ends a mode the way Escape does (`<Esc>`, `<C-[>`, `<C-c>`).
    pub fn escapes(self) -> bool {
        matches!(self, Key::Esc | Key::Ctrl('[') | Key::Ctrl('c'))
    }
}

/// The names between angle brackets, as Vim writes them (any case is read).
const NAMED: &[(&str, Key)] = &[
    ("esc", Key::Esc),
    ("cr", Key::Enter),
    ("enter", Key::Enter),
    ("return", Key::Enter),
    ("bs", Key::Backspace),
    ("del", Key::Delete),
    ("tab", Key::Tab),
    ("left", Key::Left),
    ("right", Key::Right),
    ("up", Key::Up),
    ("down", Key::Down),
    ("home", Key::Home),
    ("end", Key::End),
    ("space", Key::Char(' ')),
    ("lt", Key::Char('<')),
    ("bar", Key::Char('|')),
    ("bslash", Key::Char('\\')),
];

/// Why some keys could not be read.
#[derive(Debug, PartialEq, Eq)]
pub enum KeysError {
    /// `<…>` names no key Pyrite knows.
    Unknown(String),
    /// More than [`MAX_KEYS`].
    TooMany,
}

impl fmt::Display for KeysError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeysError::Unknown(name) => write!(f, "no key is named <{name}> (write < as <lt>)"),
            KeysError::TooMany => write!(f, "more than {MAX_KEYS} keys at once"),
        }
    }
}

/// The keys `notation` writes. A `<` that opens no name it knows, with no `>` after it, is
/// the character itself (as Vim reads `a<b`).
pub fn parse(notation: &str) -> Result<Vec<Key>, KeysError> {
    let mut keys = Vec::new();
    let mut rest = notation;
    while let Some(c) = rest.chars().next() {
        if keys.len() >= MAX_KEYS {
            return Err(KeysError::TooMany);
        }
        let after = rest.get(c.len_utf8()..).unwrap_or("");
        if c == '<'
            && let Some(close) = after.find('>')
            && let Some(name) = after.get(..close)
            && !name.is_empty()
            && !name.contains('<')
        {
            keys.push(named(name)?);
            rest = after.get(close + 1..).unwrap_or("");
            continue;
        }
        keys.push(Key::Char(c));
        rest = after;
    }
    Ok(keys)
}

fn named(name: &str) -> Result<Key, KeysError> {
    let lower = name.to_lowercase();
    if let Some(ctrl) = lower.strip_prefix("c-") {
        let mut chars = ctrl.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return Ok(Key::Ctrl(c));
        }
    }
    NAMED
        .iter()
        .find(|(n, _)| *n == lower)
        .map(|(_, k)| *k)
        .ok_or_else(|| KeysError::Unknown(name.chars().take(20).collect()))
}

/// The notation of `keys`, as [`parse`] reads it back.
pub fn notation(keys: &[Key]) -> String {
    let mut out = String::new();
    for k in keys {
        match k {
            Key::Char('<') => out.push_str("<lt>"),
            Key::Char(c) => out.push(*c),
            Key::Ctrl(c) => {
                out.push_str("<C-");
                out.push(*c);
                out.push('>');
            }
            other => {
                let name = NAMED.iter().find(|(_, key)| key == other).map_or("?", |(n, _)| n);
                out.push('<');
                // Vim's own spelling of the names: `<Esc>`, `<CR>`, `<BS>`.
                out.push_str(&match name {
                    "cr" | "bs" => name.to_uppercase(),
                    _ => capitalized(name),
                });
                out.push('>');
            }
        }
    }
    out
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_in_vims_notation_and_written_back() {
        let keys = parse("d2w<Esc>ci\"x<CR><C-r><lt>a<b").unwrap();
        assert_eq!(
            keys,
            vec![
                Key::Char('d'),
                Key::Char('2'),
                Key::Char('w'),
                Key::Esc,
                Key::Char('c'),
                Key::Char('i'),
                Key::Char('"'),
                Key::Char('x'),
                Key::Enter,
                Key::Ctrl('r'),
                Key::Char('<'),
                Key::Char('a'),
                Key::Char('<'),
                Key::Char('b'),
            ]
        );
        assert_eq!(notation(&keys), "d2w<Esc>ci\"x<CR><C-r><lt>a<lt>b");
        assert_eq!(parse(&notation(&keys)).unwrap(), keys);
        assert_eq!(parse("<esc><ESC>").unwrap(), vec![Key::Esc, Key::Esc]);
    }

    #[test]
    fn unknown_names_and_floods_are_refused() {
        assert_eq!(parse("<nope>"), Err(KeysError::Unknown("nope".into())));
        assert_eq!(parse(&"x".repeat(MAX_KEYS + 1)), Err(KeysError::TooMany));
        assert_eq!(parse("<>").unwrap(), vec![Key::Char('<'), Key::Char('>')]);
        assert_eq!(parse("é<C-é>").unwrap(), vec![Key::Char('é'), Key::Ctrl('é')]);
    }
}
