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

use pyrite_model::Document;
use serde::Serialize;

use languages::{C_LIKE, Keys, SPECS, Spec};

/// What a token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Token {
    /// A word the language keeps for itself.
    Keyword,
    /// Between quotes, quotes included.
    String,
    /// What the language doesn't read.
    Comment,
    /// A number.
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
    /// Nothing: the next line starts afresh.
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
    /// The block's language.
    pub lang: Lang,
    /// What the line before left open.
    pub carry: Carry,
}

/// For each block: its [`CodeLine`] when it is a line inside a fenced block of a known
/// language (the fences themselves are not).
pub fn lines(doc: &Document) -> Vec<Option<CodeLine>> {
    let mut out = vec![None; doc.blocks.len()];
    for fence in doc.fences() {
        let info = doc.block(fence.open()).map_or("", |b| b.text.trim_start().trim_start_matches(['`', '~']));
        let Some(lang) = Lang::named(info) else { continue };
        // What each line leaves open (a block comment, a long string) carries to the next.
        let mut carry = Carry::Nothing;
        for i in fence.body() {
            let Some(b) = doc.block(i) else { break };
            let line = CodeLine { lang, carry };
            if let Some(slot) = out.get_mut(i) {
                *slot = Some(line);
            }
            carry = highlight(&b.text, line).1;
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
///
/// A scan from left to right (`Scan`): what the previous line left open is finished first,
/// then at each place the rules are tried in order (inside a tag, block comments, tags and
/// entities, line comments, Rust characters, strings, numbers, `$` variables, `@` names,
/// `#`/`!` keywords, names) and the first that applies takes its token.
pub fn highlight(text: &str, code: CodeLine) -> (Vec<(Range<usize>, Token)>, Carry) {
    let mut scan = Scan { text, spec: code.lang.spec(), out: Vec::new(), i: 0, in_tag: false };
    if text.len() > crate::inline::MAX_INLINE_BYTES {
        return (scan.out, Carry::Nothing);
    }
    if let Some(carry) = scan.resume(code.carry) {
        return (scan.out, carry);
    }
    while scan.i < text.len() {
        let Some(c) = text.get(scan.i..).and_then(|r| r.chars().next()) else { break };
        let flow = scan
            .in_tag(c)
            .or_else(|| scan.block_comment())
            .or_else(|| scan.markup(c))
            .or_else(|| scan.line_comment(c))
            .or_else(|| scan.rust_char(c))
            .or_else(|| scan.string())
            .or_else(|| scan.number(c))
            .or_else(|| scan.dollar(c))
            .or_else(|| scan.at(c))
            .or_else(|| scan.signed_keyword(c))
            .or_else(|| scan.name(c));
        match flow {
            Some(Flow::Next) => {}
            Some(Flow::Stop(carry)) => return (scan.out, carry),
            None => scan.i = scan.i.saturating_add(c.len_utf8()),
        }
    }
    let carry = if scan.in_tag { Carry::Tag } else { Carry::Nothing };
    (scan.out, carry)
}

/// What a rule of [`Scan`] did where it applied: go on from the scan's new place, or stop
/// (the rest of the line taken), leaving this open for the next line.
enum Flow {
    Next,
    Stop(Carry),
}

/// A line being cut into tokens: the language's rules, the tokens so far, the place reached,
/// and whether it is inside a markup tag.
struct Scan<'a> {
    text: &'a str,
    spec: &'static languages::Spec,
    out: Vec<(Range<usize>, Token)>,
    i: usize,
    in_tag: bool,
}

impl Scan<'_> {
    /// A token from the scan's place to `end`, and the scan goes on from there.
    fn take(&mut self, end: usize, kind: Token) -> Option<Flow> {
        self.out.push((self.i..end, kind));
        self.i = end;
        Some(Flow::Next)
    }

    /// The rest of the line is one token, and it stays open.
    fn rest_is(&mut self, kind: Token, carry: Carry) -> Option<Flow> {
        self.out.push((self.i..self.text.len(), kind));
        Some(Flow::Stop(carry))
    }

    /// The character after the one at the scan's place starts at.
    fn step(&self, c: char) -> usize {
        self.i.saturating_add(c.len_utf8())
    }

    /// Finish what the previous line left open; `Some`: it is still open at the line's end.
    fn resume(&mut self, carry: Carry) -> Option<Carry> {
        let (text, len) = (self.text, self.text.len());
        match carry {
            Carry::Nothing => {}
            Carry::Tag => self.in_tag = true,
            Carry::Comment => {
                let close = self.spec.block_comment.map_or("", |(_, c)| c);
                match text.find(close).filter(|_| !close.is_empty()) {
                    Some(e) => {
                        self.i = e.saturating_add(close.len());
                        self.out.push((0..self.i, Token::Comment));
                    }
                    None => {
                        self.out.push((0..len, Token::Comment));
                        return Some(Carry::Comment);
                    }
                }
            }
            Carry::Str(q) => match string_end(text, 0, q) {
                Some(e) => {
                    self.out.push((0..e, Token::String));
                    self.i = e;
                }
                None => {
                    self.out.push((0..len, Token::String));
                    return Some(Carry::Str(q));
                }
            },
        }
        None
    }

    /// Inside a markup tag: attribute values are strings, attribute names properties; `>` or
    /// `/>` ends the tag.
    fn in_tag(&mut self, c: char) -> Option<Flow> {
        if !(self.spec.markup && self.in_tag) {
            return None;
        }
        let (text, step) = (self.text, self.step(c));
        let rest = text.get(self.i..).unwrap_or("");
        if rest.starts_with("/>") || c == '>' {
            self.in_tag = false;
        } else if c == '"' || c == '\'' {
            let end = text
                .get(step..)
                .and_then(|r| r.find(c))
                .map_or(text.len(), |e| step.saturating_add(e).saturating_add(1));
            return self.take(end, Token::String);
        } else if c.is_alphabetic() || c == '_' {
            let mut end = name_end(text, self.i, true);
            while matches!(char_at(text, end), Some(':' | '.')) {
                end = name_end(text, end.saturating_add(1), true);
            }
            return self.take(end, Token::Property);
        }
        self.i = step;
        Some(Flow::Next)
    }

    /// A block comment, to its end or (open) to the line's end.
    fn block_comment(&mut self) -> Option<Flow> {
        let (open, close) = self.spec.block_comment?;
        if !self.text.get(self.i..)?.starts_with(open) {
            return None;
        }
        let from = self.i.saturating_add(open.len());
        match self.text.get(from..).and_then(|r| r.find(close)) {
            Some(e) => self.take(from.saturating_add(e).saturating_add(close.len()), Token::Comment),
            None => self.rest_is(Token::Comment, Carry::Comment),
        }
    }

    /// Markup outside a tag: a tag's name opens it (a keyword), `&name;` is an entity (a
    /// literal); everything else is text. Markup has no other rule.
    fn markup(&mut self, c: char) -> Option<Flow> {
        if !self.spec.markup {
            return None;
        }
        let (text, step) = (self.text, self.step(c));
        if c == '<' && char_at(text, step).is_some_and(|n| n.is_alphabetic() || matches!(n, '/' | '!' | '?')) {
            let mut from = step;
            if let Some(n @ ('/' | '!' | '?')) = char_at(text, from) {
                from = from.saturating_add(n.len_utf8());
            }
            let end = name_end(text, from, true);
            if end > from {
                self.out.push((from..end, Token::Keyword));
            }
            self.in_tag = true;
            self.i = end.max(step);
            return Some(Flow::Next);
        }
        if c == '&' {
            let end = name_end(text, step, false);
            if char_at(text, end) == Some(';') {
                return self.take(end.saturating_add(1), Token::Literal);
            }
        }
        self.i = step;
        Some(Flow::Next)
    }

    /// A line comment takes the rest of the line (`#` only at the start or after a space where
    /// the language says so).
    fn line_comment(&mut self, c: char) -> Option<Flow> {
        let rest = self.text.get(self.i..)?;
        let hash_ok = !self.spec.hash_after_space || prev_char(self.text, self.i).is_none_or(char::is_whitespace);
        if self.spec.line_comments.iter().any(|lc| rest.starts_with(lc)) && (c != '#' || hash_ok) {
            let carry = if self.in_tag { Carry::Tag } else { Carry::Nothing };
            return self.rest_is(Token::Comment, carry);
        }
        None
    }

    /// Rust: `'a'` is a character, `'a` a lifetime (left as it is).
    fn rust_char(&mut self, c: char) -> Option<Flow> {
        if !(self.spec.rust_chars && c == '\'') {
            return None;
        }
        let (text, step) = (self.text, self.step(c));
        let end = match char_at(text, step) {
            Some('\\') => {
                text.get(step..).and_then(|r| r.get(1..)).and_then(|r| r.find('\'')).map(|e| step + 1 + e + 1)
            }
            Some(ch) if char_at(text, step.saturating_add(ch.len_utf8())) == Some('\'') => {
                Some(step.saturating_add(ch.len_utf8()).saturating_add(1))
            }
            _ => None,
        };
        match end.filter(|e| *e <= text.len()) {
            Some(e) => self.take(e, Token::String),
            None => {
                self.i = name_end(text, step, false).max(step);
                Some(Flow::Next)
            }
        }
    }

    /// A string (a key when a key separator follows it); unclosed, it runs to the line's end
    /// and, for the quotes that allow it, to the next line.
    fn string(&mut self) -> Option<Flow> {
        let rest = self.text.get(self.i..)?;
        let q = self.spec.quotes.iter().find(|q| rest.starts_with(**q))?;
        match string_end(self.text, self.i.saturating_add(q.len()), q) {
            Some(end) => {
                let kind = if is_key(self.text, end, self.spec.keys, true) { Token::Property } else { Token::String };
                self.take(end, kind)
            }
            None => {
                let carry = if self.spec.multiline.contains(q) { Carry::Str(q) } else { Carry::Nothing };
                self.rest_is(Token::String, carry)
            }
        }
    }

    /// A number (not inside a name: names are taken whole), with its suffix or unit.
    fn number(&mut self, c: char) -> Option<Flow> {
        let step = self.step(c);
        if !(c.is_ascii_digit() || (c == '.' && char_at(self.text, step).is_some_and(|n| n.is_ascii_digit()))) {
            return None;
        }
        let mut end = step;
        while let Some(n) = char_at(self.text, end) {
            if !(n.is_ascii_alphanumeric() || n == '_' || n == '.' || n == '%') {
                break;
            }
            end = end.saturating_add(1);
        }
        self.take(end, Token::Number)
    }

    /// `$name`, `${name}`, `$1`, `$?`… (shells): a variable, or a literal for the names the
    /// language lists (PowerShell's `$true`).
    fn dollar(&mut self, c: char) -> Option<Flow> {
        if !(self.spec.dollar && c == '$') {
            return None;
        }
        let (text, step) = (self.text, self.step(c));
        let end = match char_at(text, step) {
            Some('{') => text.get(step..).and_then(|r| r.find('}')).map_or(text.len(), |e| step + e + 1),
            Some(n) if n.is_alphabetic() || n == '_' => name_end(text, step, false),
            Some(n) if n.is_ascii_digit() || matches!(n, '@' | '?' | '#' | '*' | '!' | '$' | '-') => {
                step.saturating_add(1)
            }
            _ => step,
        };
        if end <= step {
            return None;
        }
        let word = text.get(self.i..end).unwrap_or("");
        let literal = self.spec.literals.iter().any(|l| l.eq_ignore_ascii_case(word));
        self.take(end, if literal { Token::Literal } else { Token::Variable })
    }

    /// `@name`: a keyword (CSS at-rules) or a function (decorators), as the language says.
    fn at(&mut self, c: char) -> Option<Flow> {
        let kind = self.spec.at.filter(|_| c == '@')?;
        let (text, step) = (self.text, self.step(c));
        let end = name_end(text, step, true);
        if end > step { self.take(end, kind) } else { None }
    }

    /// `#include`, `!important`: a keyword with its sign.
    fn signed_keyword(&mut self, c: char) -> Option<Flow> {
        if !((c == '#' || c == '!') && self.spec.keywords.iter().any(|k| k.starts_with(c))) {
            return None;
        }
        let end = name_end(self.text, self.step(c), false);
        let word = self.text.get(self.i..end).unwrap_or("");
        if self.spec.keywords.contains(&word) { self.take(end, Token::Keyword) } else { None }
    }

    /// A name: a key (before a key separator), a keyword, a literal, a function (before `(`),
    /// a type (capitalized), or nothing; after a `.`, never a keyword or a key.
    fn name(&mut self, c: char) -> Option<Flow> {
        if !(c.is_alphabetic() || c == '_') {
            return None;
        }
        let (text, spec) = (self.text, self.spec);
        let end = name_end(text, self.i, spec.dashes);
        let word = text.get(self.i..end).unwrap_or("");
        let is = |list: &[&str]| {
            if spec.any_case { list.iter().any(|k| k.eq_ignore_ascii_case(word)) } else { list.contains(&word) }
        };
        let after_dot = prev_char(text, self.i) == Some('.');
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
        match kind {
            Some(k) => self.take(end, k),
            None => {
                self.i = end;
                Some(Flow::Next)
            }
        }
    }
}
