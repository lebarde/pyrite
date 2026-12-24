//! Registers: where yanked and deleted text goes, and whether it was whole lines (it is put
//! back as lines then). Vim's names: the unnamed register `"`, `a` to `z` (`A` to `Z` add to
//! them), `0` the last yank, `+` and `*` the clipboard. Emacs's kill ring will be another face
//! of the same store.

use std::collections::BTreeMap;

/// The most text one register holds: a note's worth (adding to a register again and again
/// must not grow without end).
pub const MAX_REGISTER: usize = pyrite_model::MAX_DOC_BYTES;

/// What a register holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Register {
    /// What was yanked or deleted.
    pub text: String,
    /// Whole lines (`yy`, `dd`): put back above or below the caret's line.
    pub lines: bool,
    /// A block of columns (`<C-v>` then `y`): each line put back at the caret's column, on the
    /// lines from the caret's down.
    pub block: bool,
}

/// The registers of a keymap.
#[derive(Clone, Debug, Default)]
pub struct Registers {
    unnamed: Register,
    yanked: Register,
    named: BTreeMap<char, Register>,
}

/// Whether `name` writes to the clipboard.
pub fn is_clipboard(name: char) -> bool {
    matches!(name, '+' | '*')
}

/// Whether `name` is a register's name a keymap takes after `"`.
pub fn is_name(name: char) -> bool {
    name.is_ascii_alphabetic() || matches!(name, '"' | '0' | '+' | '*' | '_')
}

impl Registers {
    /// What register `name` holds (`None`: the unnamed one). The clipboard's is `clipboard`:
    /// whole lines when it ends with a line break, as Vim reads it.
    pub fn get(&self, name: Option<char>, clipboard: &str) -> Register {
        match name {
            None | Some('"') => self.unnamed.clone(),
            Some('0') => self.yanked.clone(),
            Some(c) if is_clipboard(c) => match clipboard.strip_suffix('\n') {
                Some(text) => Register { text: text.to_string(), lines: true, block: false },
                None => Register { text: clipboard.to_string(), lines: false, block: false },
            },
            Some(c) => self.named.get(&c.to_ascii_lowercase()).cloned().unwrap_or_default(),
        }
    }

    /// Text was taken into register `name`: yanked (`yank`) or deleted. It goes to the unnamed
    /// register too, and a yank to `0`; `_` keeps nothing. Answers the clipboard's new text
    /// when `name` is the clipboard.
    pub fn store(&mut self, name: Option<char>, reg: Register, yank: bool) -> Option<String> {
        if name == Some('_') {
            return None;
        }
        let mut reg = reg;
        if let Some(c) = name.filter(char::is_ascii_uppercase) {
            let held = self.named.entry(c.to_ascii_lowercase()).or_default();
            // Adding lines to characters (or the other way) makes lines of both, as in Vim.
            if held.lines || reg.lines {
                if !held.text.is_empty() || held.lines {
                    held.text.push('\n');
                }
                held.lines = true;
            }
            if held.text.len().saturating_add(reg.text.len()) <= MAX_REGISTER {
                held.text.push_str(&reg.text);
            }
            reg = held.clone();
        } else if let Some(c) = name.filter(char::is_ascii_lowercase) {
            self.named.insert(c, reg.clone());
        }
        if yank {
            self.yanked = reg.clone();
        }
        let copied = name.filter(|c| is_clipboard(*c)).map(|_| {
            let mut text = reg.text.clone();
            if reg.lines {
                text.push('\n');
            }
            text
        });
        self.unnamed = reg;
        copied
    }
}

impl Registers {
    /// A macro recorded into register `name` (`qa`; `qA` adds to it): the unnamed register
    /// keeps what it holds, as in Vim.
    pub fn record(&mut self, name: char, text: String) {
        let lower = name.to_ascii_lowercase();
        let held = self.named.entry(lower).or_default();
        if name.is_ascii_uppercase() {
            if held.text.len().saturating_add(text.len()) <= MAX_REGISTER {
                held.text.push_str(&text);
            }
        } else {
            *held = Register { text, lines: false, block: false };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(text: &str, lines: bool) -> Register {
        Register { text: text.into(), lines, block: false }
    }

    #[test]
    fn named_unnamed_yanked_and_clipboard() {
        let mut regs = Registers::default();
        assert_eq!(regs.store(Some('a'), r("one", false), true), None);
        assert_eq!(regs.get(None, ""), r("one", false));
        regs.store(None, r("gone", true), false);
        assert_eq!(regs.get(Some('0'), ""), r("one", false), "a delete leaves the last yank");
        assert_eq!(regs.get(None, ""), r("gone", true));
        regs.store(Some('A'), r("two", false), true);
        assert_eq!(regs.get(Some('a'), ""), r("onetwo", false));
        regs.store(Some('A'), r("line", true), true);
        assert_eq!(regs.get(Some('a'), ""), r("onetwo\nline", true));
        assert_eq!(regs.store(Some('+'), r("l", true), true), Some("l\n".into()));
        assert_eq!(regs.get(Some('+'), "x\n"), r("x", true));
        assert_eq!(regs.get(Some('*'), "x"), r("x", false));
        regs.store(Some('_'), r("void", false), false);
        assert_eq!(regs.get(None, ""), r("l", true), "the black hole keeps nothing");
        assert_eq!(regs.get(Some('q'), ""), Register::default());
    }
}
