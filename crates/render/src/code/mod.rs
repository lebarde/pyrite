//! Code blocks' syntax highlighting: the fence's language (```` ```rust ````) picks a small
//! description of the language (its keywords, comments, strings…), and each line of the block
//! is cut into tokens: keywords, strings, comments, numbers, literals (`true`, `None`…),
//! types, function names, variables (`$HOME`) and properties (`key:` in YAML, JSON, CSS).
//! Each token is a `span.code-*` node, so a theme colours it (`--code-keyword`…).
//!
//! Lines are independent except for what a line leaves open: a block comment, a string over
//! several lines (Python's `"""`, JavaScript's `` ` ``), an HTML tag. [`lines`] walks each
//! block once and hands every line what the previous one left open ([`Carry`]). A language
//! Pyrite doesn't know renders as plain code, as Obsidian does.

mod languages;
#[cfg(test)]
mod tests;

use std::ops::Range;

use pyrite_model::{BlockKind, Document, line};
use serde::Serialize;

use languages::{C_LIKE, Keys, SPECS, Spec};

/// What a token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Token {
    Keyword,
    String,
    Comment,
    Number,
    /// `true`, `false`, `null`, `None`…
    Literal,
    /// A capitalized name in languages that name types so.
    Type,
    /// A name followed by `(`.
    Function,
    /// `$name` in shells.
    Variable,
    /// A key: `key:` in YAML and CSS, `"key":` in JSON, `key =` in TOML, an HTML attribute.
    Property,
}

impl Token {
    /// The token's class in the style tree.
    pub fn class(self) -> &'static str {
        match self {
            Token::Keyword => "code-keyword",
            Token::String => "code-string",
            Token::Comment => "code-comment",
            Token::Number => "code-number",
            Token::Literal => "code-literal",
            Token::Type => "code-type",
            Token::Function => "code-function",
            Token::Variable => "code-variable",
            Token::Property => "code-property",
        }
    }
}

/// Every token class, for the style vocabulary.
pub const CLASSES: &[&str] = &[
    "code-keyword",
    "code-string",
    "code-comment",
    "code-number",
    "code-literal",
    "code-type",
    "code-function",
    "code-variable",
    "code-property",
];

/// A language Pyrite highlights (an index into its descriptions).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Lang(usize);

impl Lang {
    /// The language a fence names (its info string's first word, any case).
    pub fn named(info: &str) -> Option<Lang> {
        let name = info.split_whitespace().next()?.trim_matches(['{', '}', '.']).to_lowercase();
        SPECS.iter().position(|s| s.names.contains(&name.as_str())).map(Lang)
    }

    /// The name Pyrite knows it by.
    pub fn name(self) -> &'static str {
        self.spec().names.first().copied().unwrap_or("")
    }

    fn spec(self) -> &'static Spec {
        SPECS.get(self.0).unwrap_or(&C_LIKE)
    }
}

/// What a line leaves open for the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Carry {
    #[default]
    Nothing,
    /// A block comment.
    Comment,
    /// A string, closed by this quote.
    Str(&'static str),
    /// Inside an HTML tag.
    Tag,
}

/// A line inside a code block whose language Pyrite knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CodeLine {
    pub lang: Lang,
    pub carry: Carry,
}

/// For each block: its [`CodeLine`] when it is a line inside a fenced block of a known
/// language (the fences themselves are not).
pub fn lines(doc: &Document) -> Vec<Option<CodeLine>> {
    let mut out = vec![None; doc.blocks.len()];
    // The open fence, its language and what the last line left open.
    let mut open: Option<((u8, usize), Option<Lang>, Carry)> = None;
    for (i, b) in doc.blocks.iter().enumerate() {
        if b.kind != BlockKind::CodeBlock {
            open = None;
            continue;
        }
        match open {
            None => {
                if let Some(fence) = line::fence_open(&b.text) {
                    let info = b.text.trim_start().trim_start_matches(['`', '~']);
                    open = Some((fence, Lang::named(info), Carry::Nothing));
                }
            }
            Some((fence, lang, carry)) => {
                if line::fence_closes(&b.text, fence) {
                    open = None;
                    continue;
                }
                if let Some(lang) = lang {
                    if let Some(slot) = out.get_mut(i) {
                        *slot = Some(CodeLine { lang, carry });
                    }
                    open = Some((fence, Some(lang), highlight(&b.text, CodeLine { lang, carry }).1));
                }
            }
        }
    }
    out
}

fn char_at(text: &str, i: usize) -> Option<char> {
    text.get(i..)?.chars().next()
}

fn prev_char(text: &str, i: usize) -> Option<char> {
    text.get(..i)?.chars().next_back()
}

/// Where the string opened with `quote` closes (after the closing quote), from `from`;
/// a backslash escapes the next character.
fn string_end(text: &str, from: usize, quote: &str) -> Option<usize> {
    let mut i = from;
    while i < text.len() {
        let rest = text.get(i..)?;
        if rest.starts_with(quote) {
            return Some(i.saturating_add(quote.len()));
        }
        let c = rest.chars().next()?;
        i = i.saturating_add(c.len_utf8());
        if c == '\\' {
            i = i.saturating_add(char_at(text, i).map_or(0, char::len_utf8));
        }
    }
    None
}

/// The end of a name starting at `i`.
fn name_end(text: &str, i: usize, dashes: bool) -> usize {
    let mut j = i;
    while let Some(c) = char_at(text, j) {
        if !(c.is_alphanumeric() || c == '_' || (dashes && c == '-')) {
            break;
        }
        j = j.saturating_add(c.len_utf8());
    }
    j
}

/// The first character at or after `i` that isn't a space or tab.
fn next_visible(text: &str, i: usize) -> Option<(usize, char)> {
    let mut j = i;
    while let Some(c) = char_at(text, j) {
        if c != ' ' && c != '\t' {
            return Some((j, c));
        }
        j = j.saturating_add(c.len_utf8());
    }
    None
}

/// Whether a key separator follows a name or string ending at `end`.
fn is_key(text: &str, end: usize, keys: Keys, quoted: bool) -> bool {
    match (keys, next_visible(text, end)) {
        (Keys::Colon, Some((j, ':'))) => {
            // `a:hover` in CSS is a selector, `key: value` a key; a quoted key needs no space.
            quoted || char_at(text, j.saturating_add(1)).is_none_or(char::is_whitespace)
        }
        (Keys::Equals, Some((_, '='))) => true,
        _ => false,
    }
}

/// Cut a line of code into tokens; also what it leaves open for the next line. Lines longer
/// than [`crate::inline::MAX_INLINE_BYTES`] are not highlighted.
pub fn highlight(text: &str, code: CodeLine) -> (Vec<(Range<usize>, Token)>, Carry) {
    let spec = code.lang.spec();
    let mut out: Vec<(Range<usize>, Token)> = Vec::new();
    if text.len() > crate::inline::MAX_INLINE_BYTES {
        return (out, Carry::Nothing);
    }
    let len = text.len();
    let mut i = 0usize;
    let mut in_tag = false;
    // What the previous line left open.
    match code.carry {
        Carry::Nothing => {}
        Carry::Tag => in_tag = true,
        Carry::Comment => {
            let close = spec.block_comment.map_or("", |(_, c)| c);
            match text.find(close).filter(|_| !close.is_empty()) {
                Some(e) => {
                    i = e.saturating_add(close.len());
                    out.push((0..i, Token::Comment));
                }
                None => {
                    out.push((0..len, Token::Comment));
                    return (out, Carry::Comment);
                }
            }
        }
        Carry::Str(q) => match string_end(text, 0, q) {
            Some(e) => {
                out.push((0..e, Token::String));
                i = e;
            }
            None => {
                out.push((0..len, Token::String));
                return (out, Carry::Str(q));
            }
        },
    }
    while i < len {
        let Some(rest) = text.get(i..) else { break };
        let Some(c) = rest.chars().next() else { break };
        let step = i.saturating_add(c.len_utf8());
        if spec.markup && in_tag {
            if rest.starts_with("/>") || c == '>' {
                in_tag = false;
            } else if c == '"' || c == '\'' {
                let end =
                    text.get(step..).and_then(|r| r.find(c)).map_or(len, |e| step.saturating_add(e).saturating_add(1));
                out.push((i..end, Token::String));
                i = end;
                continue;
            } else if c.is_alphabetic() || c == '_' {
                let mut end = name_end(text, i, true);
                while matches!(char_at(text, end), Some(':' | '.')) {
                    end = name_end(text, end.saturating_add(1), true);
                }
                out.push((i..end, Token::Property));
                i = end;
                continue;
            }
            i = step;
            continue;
        }
        // Block comments.
        if let Some((open, close)) = spec.block_comment
            && rest.starts_with(open)
        {
            let from = i.saturating_add(open.len());
            match text.get(from..).and_then(|r| r.find(close)) {
                Some(e) => {
                    let end = from.saturating_add(e).saturating_add(close.len());
                    out.push((i..end, Token::Comment));
                    i = end;
                    continue;
                }
                None => {
                    out.push((i..len, Token::Comment));
                    return (out, Carry::Comment);
                }
            }
        }
        if spec.markup {
            if c == '<' && char_at(text, step).is_some_and(|n| n.is_alphabetic() || matches!(n, '/' | '!' | '?')) {
                let mut from = step;
                if let Some(n @ ('/' | '!' | '?')) = char_at(text, from) {
                    from = from.saturating_add(n.len_utf8());
                }
                let end = name_end(text, from, true);
                if end > from {
                    out.push((from..end, Token::Keyword));
                }
                in_tag = true;
                i = end.max(step);
                continue;
            }
            if c == '&' {
                let end = name_end(text, step, false);
                if char_at(text, end) == Some(';') {
                    out.push((i..end.saturating_add(1), Token::Literal));
                    i = end.saturating_add(1);
                    continue;
                }
            }
            i = step;
            continue;
        }
        // Line comments.
        let hash_ok = !spec.hash_after_space || prev_char(text, i).is_none_or(char::is_whitespace);
        if spec.line_comments.iter().any(|lc| rest.starts_with(lc)) && (c != '#' || hash_ok) {
            out.push((i..len, Token::Comment));
            break;
        }
        // Rust: `'a'` is a character, `'a` a lifetime.
        if spec.rust_chars && c == '\'' {
            let end = match char_at(text, step) {
                Some('\\') => {
                    text.get(step..).and_then(|r| r.get(1..)).and_then(|r| r.find('\'')).map(|e| step + 1 + e + 1)
                }
                Some(ch) if char_at(text, step.saturating_add(ch.len_utf8())) == Some('\'') => {
                    Some(step.saturating_add(ch.len_utf8()).saturating_add(1))
                }
                _ => None,
            };
            match end.filter(|e| *e <= len) {
                Some(e) => {
                    out.push((i..e, Token::String));
                    i = e;
                }
                None => i = name_end(text, step, false).max(step),
            }
            continue;
        }
        // Strings.
        if let Some(q) = spec.quotes.iter().find(|q| rest.starts_with(**q)) {
            let from = i.saturating_add(q.len());
            match string_end(text, from, q) {
                Some(end) => {
                    let kind = if is_key(text, end, spec.keys, true) { Token::Property } else { Token::String };
                    out.push((i..end, kind));
                    i = end;
                }
                None => {
                    out.push((i..len, Token::String));
                    let carry = if spec.multiline.contains(q) { Carry::Str(q) } else { Carry::Nothing };
                    return (out, carry);
                }
            }
            continue;
        }
        // Numbers (not inside a name: names are taken whole below).
        if c.is_ascii_digit() || (c == '.' && char_at(text, step).is_some_and(|n| n.is_ascii_digit())) {
            let mut end = step;
            while let Some(n) = char_at(text, end) {
                if !(n.is_ascii_alphanumeric() || n == '_' || n == '.' || n == '%') {
                    break;
                }
                end = end.saturating_add(1);
            }
            out.push((i..end, Token::Number));
            i = end;
            continue;
        }
        if spec.dollar && c == '$' {
            let end = match char_at(text, step) {
                Some('{') => text.get(step..).and_then(|r| r.find('}')).map_or(len, |e| step + e + 1),
                Some(n) if n.is_alphabetic() || n == '_' => name_end(text, step, false),
                Some(n) if n.is_ascii_digit() || matches!(n, '@' | '?' | '#' | '*' | '!' | '$' | '-') => {
                    step.saturating_add(1)
                }
                _ => step,
            };
            if end > step {
                let word = text.get(i..end).unwrap_or("");
                let kind = if spec.literals.iter().any(|l| l.eq_ignore_ascii_case(word)) {
                    Token::Literal
                } else {
                    Token::Variable
                };
                out.push((i..end, kind));
                i = end;
                continue;
            }
        }
        if let Some(kind) = spec.at
            && c == '@'
        {
            let end = name_end(text, step, true);
            if end > step {
                out.push((i..end, kind));
                i = end;
                continue;
            }
        }
        // `#include`, `!important`: a keyword with its sign.
        if (c == '#' || c == '!') && spec.keywords.iter().any(|k| k.starts_with(c)) {
            let end = name_end(text, step, false);
            let word = text.get(i..end).unwrap_or("");
            if spec.keywords.contains(&word) {
                out.push((i..end, Token::Keyword));
                i = end;
                continue;
            }
        }
        // Names.
        if c.is_alphabetic() || c == '_' {
            let end = name_end(text, i, spec.dashes);
            let word = text.get(i..end).unwrap_or("");
            let is = |list: &[&str]| {
                if spec.any_case { list.iter().any(|k| k.eq_ignore_ascii_case(word)) } else { list.contains(&word) }
            };
            let after_dot = prev_char(text, i) == Some('.');
            let kind = if is_key(text, end, spec.keys, false) && !after_dot {
                Some(Token::Property)
            } else if is(spec.keywords) && !after_dot {
                Some(Token::Keyword)
            } else if is(spec.literals) {
                Some(Token::Literal)
            } else if spec.functions && next_visible(text, end).is_some_and(|(_, n)| n == '(') {
                Some(Token::Function)
            } else if spec.types && word.chars().next().is_some_and(char::is_uppercase) {
                Some(Token::Type)
            } else {
                None
            };
            if let Some(k) = kind {
                out.push((i..end, k));
            }
            i = end;
            continue;
        }
        i = step;
    }
    (out, if in_tag { Carry::Tag } else { Carry::Nothing })
}
