//! Vim's patterns (`/`, `?`, `n`, `*`, `:s`), and its search from the caret that goes round
//! the note (`wrapscan`). Vim's patterns are "magic": `.` `*` `[…]` `^` `$` are special, while
//! `(` `)` `|` `+` `?` `{` `}` are plain characters unless a backslash makes them special
//! (`\(…\)`, `\|`); `\<` and `\>` are a word's edges, `\c` ignores case (`:help pattern`).
//! They become the `regex` crate's syntax, compiled within Pyrite's limits
//! ([`crate::query::regex`], shared with the search pane).
//!
//! All of it is Vim's: the editor's Find (`find.find`) looks for plain text, the search pane
//! has its query language. The search from the caret moves out of here when another keymap
//! needs it.

use pyrite_model::{Document, Pos};
use regex::Regex;

use crate::keymap::motion::{Class, class_of, line};

/// The longest pattern taken, in bytes (the search pane's limit).
pub const MAX_PATTERN: usize = crate::query::MAX_REGEX;

/// Why a pattern can't be used.
#[derive(Debug, PartialEq, Eq)]
pub struct BadPattern(pub String);

/// The pattern `vim` compiled.
pub fn compile(vim: &str) -> Result<Regex, BadPattern> {
    if vim.len() > MAX_PATTERN {
        return Err(BadPattern(format!("a pattern is at most {MAX_PATTERN} bytes")));
    }
    let (re, ignore_case) = translate(vim);
    crate::query::regex(&re, ignore_case)
        .map_err(|_| BadPattern(format!("not a pattern: {}", vim.chars().take(60).collect::<String>())))
}

fn escaped(c: char) -> String {
    regex::escape(&c.to_string())
}

/// Vim's magic pattern in the `regex` crate's syntax, and whether it ignores case (`\c`).
fn translate(vim: &str) -> (String, bool) {
    let mut out = String::new();
    let mut ignore_case = false;
    let mut in_class = false;
    let mut chars = vim.chars();
    while let Some(c) = chars.next() {
        if in_class {
            match c {
                ']' => {
                    in_class = false;
                    out.push(']');
                }
                '\\' => {
                    out.push('\\');
                    out.push(chars.next().unwrap_or('\\'));
                }
                '[' => out.push_str(r"\["),
                c => out.push(c),
            }
            continue;
        }
        match c {
            '\\' => match chars.next() {
                Some('<' | '>') => out.push_str(r"\b"),
                Some(c @ ('(' | ')' | '|' | '+' | '{' | '}')) => out.push(c),
                Some('?' | '=') => out.push('?'),
                Some('c') => ignore_case = true,
                Some('C') => ignore_case = false,
                Some(c @ ('d' | 'D' | 's' | 'S' | 'w' | 'W')) => {
                    out.push('\\');
                    out.push(c);
                }
                Some('t') => out.push('\t'),
                Some(c) => out.push_str(&escaped(c)),
                None => out.push_str(r"\\"),
            },
            '(' | ')' | '|' | '+' | '?' | '{' | '}' | ']' => out.push_str(&escaped(c)),
            '[' => {
                in_class = true;
                out.push('[');
            }
            c => out.push(c),
        }
    }
    (out, ignore_case)
}

/// Where the next match of `re` starts after `from` (`forward`) or before it, going round
/// the note's end once (as Vim's `wrapscan`).
pub fn find(doc: &Document, from: Pos, re: &Regex, forward: bool) -> Option<Pos> {
    let n = doc.blocks.len();
    if n == 0 {
        return None;
    }
    for step in 0..=n {
        let b = if forward { (from.block + step) % n } else { (from.block + n - step % n) % n };
        let hits = re.find_iter(line(doc, b)).map(|m| m.start());
        let here = step == 0;
        let back_home = step == n;
        let hit = if forward {
            let mut hits = hits;
            if here {
                hits.find(|s| *s > from.off)
            } else if back_home {
                hits.find(|s| *s <= from.off)
            } else {
                hits.next()
            }
        } else {
            let all: Vec<usize> = hits.collect();
            if here {
                all.iter().rev().copied().find(|s| *s < from.off)
            } else if back_home {
                all.iter().rev().copied().find(|s| *s >= from.off)
            } else {
                all.last().copied()
            }
        };
        if let Some(off) = hit {
            return Some(Pos::new(b, off));
        }
    }
    None
}

/// `*` and `#`: the word under the caret (or the first after it on the line), as a pattern
/// that matches it whole (`\<word\>`), and where it starts.
pub fn word_under(doc: &Document, at: Pos) -> Option<(String, Pos)> {
    let text = line(doc, at.block);
    let rest = text.get(at.off..)?;
    let keyword = |c: char| class_of(c, false) == Class::Word;
    let (skip, _) = rest.char_indices().find(|(_, c)| keyword(*c))?;
    // Back to the word's start when the caret is in its middle.
    let start = at.off + skip;
    let before = text.get(..start)?;
    let start = before.char_indices().rev().take_while(|(_, c)| keyword(*c)).last().map_or(start, |(i, _)| i);
    let word: String = text.get(start..)?.chars().take_while(|c| keyword(*c)).collect();
    Some((format!(r"\<{word}\>"), Pos::new(at.block, start)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vims_patterns_become_regexes() {
        assert_eq!(translate(r"f(x)+1"), (r"f\(x\)\+1".to_string(), false), "parentheses are plain in Vim");
        assert_eq!(translate(r"\(a\|b\)\+"), ("(a|b)+".to_string(), false));
        assert_eq!(translate(r"\<word\>\c"), (r"\bword\b".to_string(), true));
        assert_eq!(translate(r"^a.*[x(]$"), (r"^a.*[x(]$".to_string(), false));
        assert!(compile("[").is_err());
        assert!(compile(&"a".repeat(MAX_PATTERN + 1)).is_err());
        assert!(compile(r"\(a\{1000\}\)\{1000\}").is_err(), "too big once compiled: refused");
    }

    #[test]
    fn search_goes_round_the_note() {
        let d = Document::from_text("cat dog\nno\ncat").unwrap();
        let re = compile("cat").unwrap();
        assert_eq!(find(&d, Pos::new(0, 0), &re, true), Some(Pos::new(2, 0)));
        assert_eq!(find(&d, Pos::new(2, 0), &re, true), Some(Pos::new(0, 0)), "past the end: from the top");
        assert_eq!(find(&d, Pos::new(2, 0), &re, false), Some(Pos::new(0, 0)));
        assert_eq!(find(&d, Pos::new(0, 0), &re, false), Some(Pos::new(2, 0)), "before the start: from the bottom");
        let only = Document::from_text("one cat").unwrap();
        assert_eq!(find(&only, Pos::new(0, 4), &re, true), Some(Pos::new(0, 4)), "the only match: itself again");
        assert_eq!(find(&d, Pos::new(0, 0), &compile("bird").unwrap(), true), None);
        assert_eq!(word_under(&d, Pos::new(0, 1)), Some((r"\<cat\>".to_string(), Pos::new(0, 0))));
        assert_eq!(
            word_under(&d, Pos::new(0, 3)),
            Some((r"\<dog\>".to_string(), Pos::new(0, 4))),
            "the word after the blank"
        );
    }
}
