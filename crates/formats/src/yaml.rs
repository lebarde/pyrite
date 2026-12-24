//! YAML, as far as the files Pyrite reads in it need: maps and lists nested by indentation,
//! `[a, b]` and `{k: v}` written on one line, plain, `'single'` and `"double"` quoted scalars,
//! `|` and `>` blocks, comments. Anchors, tags and several documents in a file are not read
//! (an anchor's `&name` stays part of its text). A `.base` file is written this way.
//!
//! Reading is bounded: a file's nesting stops at [`MAX_DEPTH`], its size at [`MAX_BYTES`], and
//! a text it can't read is an error with its line, never a panic. Writing gives the shape
//! Obsidian writes: two spaces a level, a list's items indented under their key, scalars
//! quoted only where bare they would read as something else.

use std::fmt::Write as _;

/// The deepest nesting read.
pub const MAX_DEPTH: usize = 64;
/// The largest text read.
pub const MAX_BYTES: usize = 4 * 1024 * 1024;

/// A YAML value. A map keeps its keys in the order of the file.
#[derive(Clone, Debug, PartialEq)]
pub enum Yaml {
    /// `null`, `~`, or nothing after the key.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number. YAML's integers are kept as one: exact up to 2^53, more than a property holds.
    Number(f64),
    /// Text, its quotes read.
    Str(String),
    /// A list, written either way.
    List(Vec<Yaml>),
    /// A map: a list of pairs, not a hash map, for the file to be written back in its own order.
    Map(Vec<(String, Yaml)>),
}

impl Yaml {
    /// The value under `key`, in a map.
    pub fn get(&self, key: &str) -> Option<&Yaml> {
        match self {
            Yaml::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The scalar as text (a number or a boolean as YAML writes it); `None` for a list or a map.
    pub fn as_text(&self) -> Option<String> {
        match self {
            Yaml::Str(s) => Some(s.clone()),
            Yaml::Number(n) => Some(number_text(*n)),
            Yaml::Bool(b) => Some(b.to_string()),
            Yaml::Null => None,
            Yaml::List(_) | Yaml::Map(_) => None,
        }
    }

    /// The number, one written between quotes included.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Yaml::Number(n) => Some(*n),
            Yaml::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    /// The items; none for what isn't a list, so that a wrong file reads as an empty one.
    pub fn as_list(&self) -> &[Yaml] {
        match self {
            Yaml::List(l) => l,
            _ => &[],
        }
    }

    /// The pairs; none for what isn't a map.
    pub fn as_map(&self) -> &[(String, Yaml)] {
        match self {
            Yaml::Map(m) => m,
            _ => &[],
        }
    }
}

/// A number as YAML writes it: an integer without `.0`.
pub fn number_text(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

/// Why a text isn't YAML Pyrite reads, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YamlError {
    /// From 1.
    pub line: usize,
    /// What is wrong there.
    pub message: String,
}

impl std::fmt::Display for YamlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/// One line of the file: its indentation and its text after it (a comment left in).
#[derive(Clone, Debug)]
struct Line {
    indent: usize,
    text: String,
    /// From 1.
    number: usize,
}

/// YAML's blanks: spaces and tabs, and a line's `\r`. Other white space (a no-break space, a
/// form feed) is part of a value, as YAML reads it.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r')
}

/// `text` without the blanks around it.
fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Read a YAML text. An empty text is `Null`.
pub fn parse(text: &str) -> Result<Yaml, YamlError> {
    if text.len() > MAX_BYTES {
        return Err(YamlError { line: 1, message: format!("larger than {MAX_BYTES} bytes") });
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines: Vec<Line> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let body = raw.trim_start_matches(' ');
        if body.starts_with('\t') {
            return Err(YamlError { line: i + 1, message: "a tab can't indent YAML".into() });
        }
        let indent = raw.len() - body.len();
        lines.push(Line { indent, text: body.trim_end_matches(is_space).to_string(), number: i + 1 });
    }
    let mut p = Parser { lines, at: 0 };
    p.skip_blank();
    if p.peek().is_some_and(|l| l.text == "---") {
        p.at += 1;
    }
    p.skip_blank();
    let Some(first) = p.peek() else { return Ok(Yaml::Null) };
    let indent = first.indent;
    let value = p.node(indent, 0)?;
    p.skip_blank();
    match p.peek() {
        Some(l) if l.text != "..." && l.text != "---" => {
            Err(YamlError { line: l.number, message: "this line is outside the value above it".into() })
        }
        _ => Ok(value),
    }
}

struct Parser {
    lines: Vec<Line>,
    at: usize,
}

/// A blank or comment-only line, which belongs to no value.
fn is_blank(l: &Line) -> bool {
    l.text.is_empty() || l.text.starts_with('#')
}

/// `-` or `- …`: a list's item.
fn is_item(text: &str) -> bool {
    text == "-" || text.starts_with("- ")
}

impl Parser {
    fn peek(&self) -> Option<&Line> {
        self.lines.get(self.at)
    }

    fn skip_blank(&mut self) {
        while self.peek().is_some_and(is_blank) {
            self.at += 1;
        }
    }

    fn error(&self, message: &str) -> YamlError {
        let line = self.peek().map_or(self.lines.len().max(1), |l| l.number);
        YamlError { line, message: message.into() }
    }

    /// The value whose lines start at the current one, indented `indent`.
    fn node(&mut self, indent: usize, depth: usize) -> Result<Yaml, YamlError> {
        if depth > MAX_DEPTH {
            return Err(self.error("nested too deeply"));
        }
        self.skip_blank();
        let Some(line) = self.peek() else { return Ok(Yaml::Null) };
        if is_item(&line.text) {
            self.list(indent, depth)
        } else if split_key(&line.text).is_some() {
            self.map(indent, depth)
        } else {
            let line = line.clone();
            self.at += 1;
            let text = self.continued(&line, indent)?;
            scalar_or_flow(&text, depth).map_err(|m| YamlError { line: line.number, message: m })
        }
    }

    /// A scalar or a flow value that starts on `first` and may go on over the next lines
    /// (a `[…]` broken over lines, a plain text folded): its whole text.
    fn continued(&mut self, first: &Line, indent: usize) -> Result<String, YamlError> {
        let mut text = strip_comment(&first.text).to_string();
        let opens_flow = text.starts_with('[') || text.starts_with('{');
        let opens_quote = text.starts_with('"') || text.starts_with('\'');
        loop {
            let complete = if opens_flow {
                flow_balanced(&text)
            } else if opens_quote {
                quote_closed(&text)
            } else {
                // A plain scalar folds the more indented lines that follow it.
                !self.peek().is_some_and(|l| !is_blank(l) && l.indent > indent && split_key(&l.text).is_none())
            };
            if complete {
                return Ok(text);
            }
            let Some(next) = self.peek().cloned() else {
                return Err(self.error("a bracket or a quote never closes"));
            };
            self.at += 1;
            if text.len() > MAX_BYTES {
                return Err(self.error("a value too long"));
            }
            text.push(' ');
            text.push_str(if opens_quote { next.text.as_str() } else { strip_comment(&next.text) });
        }
    }

    fn list(&mut self, indent: usize, depth: usize) -> Result<Yaml, YamlError> {
        let mut items = Vec::new();
        loop {
            self.skip_blank();
            let Some(line) = self.peek() else { break };
            if line.indent != indent || !is_item(&line.text) {
                if line.indent > indent {
                    return Err(self.error("this line is indented more than the list's items"));
                }
                break;
            }
            if depth >= MAX_DEPTH {
                // An item is a level deeper, even an empty one (`-`, written back `- null`).
                return Err(self.error("nested too deeply"));
            }
            let rest = line.text.get(1..).unwrap_or("");
            let gap = rest.len() - rest.trim_start().len();
            let rest = rest.trim_start().to_string();
            if rest.is_empty() || rest.starts_with('#') {
                self.at += 1;
                self.skip_blank();
                match self.peek() {
                    Some(next) if next.indent > indent => {
                        let inner = next.indent;
                        items.push(self.node(inner, depth + 1)?);
                    }
                    _ => items.push(Yaml::Null),
                }
            } else {
                // The item's text stands as a line of its own, where it starts: `- a: 1` then
                // `  b: 2` is one map.
                let inner = indent + 1 + gap;
                if let Some(l) = self.lines.get_mut(self.at) {
                    l.indent = inner;
                    l.text = rest;
                }
                items.push(self.node(inner, depth + 1)?);
            }
        }
        Ok(Yaml::List(items))
    }

    fn map(&mut self, indent: usize, depth: usize) -> Result<Yaml, YamlError> {
        let mut entries: Vec<(String, Yaml)> = Vec::new();
        loop {
            self.skip_blank();
            let Some(line) = self.peek().cloned() else { break };
            if line.indent < indent {
                break;
            }
            if line.indent > indent {
                return Err(self.error("this line is indented more than the keys above it"));
            }
            if is_item(&line.text) {
                break;
            }
            let Some((key, rest)) = split_key(&line.text) else {
                return Err(self.error("a key is expected here (`key: value`)"));
            };
            if depth >= MAX_DEPTH {
                // A value is a level deeper, even an empty one (`key:`, written back `key: null`).
                return Err(self.error("nested too deeply"));
            }
            let key = key_text(key).map_err(|m| YamlError { line: line.number, message: m })?;
            let rest = trim(strip_comment(rest)).to_string();
            self.at += 1;
            let value = if rest.is_empty() {
                self.skip_blank();
                match self.peek() {
                    Some(next) if next.indent > indent => {
                        let inner = next.indent;
                        self.node(inner, depth + 1)?
                    }
                    // `key:` then `- item` at the key's own indentation: a list.
                    Some(next) if next.indent == indent && is_item(&next.text) => self.list(indent, depth + 1)?,
                    _ => Yaml::Null,
                }
            } else if let Some(style) = block_style(&rest) {
                Yaml::Str(self.block(indent, style))
            } else {
                let first = Line { indent, text: rest, number: line.number };
                let text = self.continued(&first, indent)?;
                scalar_or_flow(&text, depth + 1).map_err(|m| YamlError { line: line.number, message: m })?
            };
            if entries.iter().any(|(k, _)| *k == key) {
                return Err(YamlError { line: line.number, message: format!("the key `{key}` is written twice") });
            }
            entries.push((key, value));
        }
        Ok(Yaml::Map(entries))
    }

    /// A `|` or `>` block's text: the lines indented more than its key.
    fn block(&mut self, indent: usize, style: Block) -> String {
        let mut raw: Vec<&Line> = Vec::new();
        let mut end = self.at;
        while let Some(l) = self.lines.get(end) {
            if !l.text.is_empty() && l.indent <= indent {
                break;
            }
            raw.push(l);
            end += 1;
        }
        // Trailing blank lines belong to what follows.
        while raw.last().is_some_and(|l| l.text.is_empty()) {
            raw.pop();
            end -= 1;
        }
        let base = raw.iter().filter(|l| !l.text.is_empty()).map(|l| l.indent).min().unwrap_or(0);
        let lines: Vec<String> = raw
            .iter()
            .map(|l| if l.text.is_empty() { String::new() } else { " ".repeat(l.indent - base) + &l.text })
            .collect();
        self.at = end;
        let mut text = if style.folded { fold(&lines) } else { lines.join("\n") };
        if !style.strip && !text.is_empty() {
            text.push('\n');
        }
        text
    }
}

#[derive(Clone, Copy)]
struct Block {
    folded: bool,
    /// `|-`: no final newline.
    strip: bool,
}

fn block_style(rest: &str) -> Option<Block> {
    let rest = trim(strip_comment(rest));
    let folded = match rest.chars().next()? {
        '|' => false,
        '>' => true,
        _ => return None,
    };
    let flags = rest.get(1..)?;
    flags
        .chars()
        .all(|c| c == '-' || c == '+' || c.is_ascii_digit())
        .then_some(Block { folded, strip: flags.contains('-') })
}

/// `>`'s lines joined: a single line break becomes a space, a blank line a break.
fn fold(lines: &[String]) -> String {
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        if l.is_empty() {
            out.push('\n');
        } else {
            if i > 0 && !out.ends_with('\n') {
                out.push(' ');
            }
            out.push_str(l);
        }
    }
    out
}

/// The key and what follows its `:`, when `text` is `key: value` or `key:` (a `:` inside quotes
/// or brackets doesn't count).
fn split_key(text: &str) -> Option<(&str, &str)> {
    if text.starts_with('[') || text.starts_with('{') {
        return None;
    }
    let found = outside_quotes(
        text,
        |i, _| i == 0,
        |i, c, prev| match c {
            '#' if prev == ' ' => Some(None),
            ':' => {
                let after = text.get(i + 1..).unwrap_or("");
                (after.is_empty() || after.starts_with(' '))
                    .then(|| text.get(..i).map(|key| (key.trim_end_matches(is_space), after)))
            }
            _ => None,
        },
    );
    found.0.flatten()
}

/// Walk `text`'s characters outside its quoted texts, `visit(index, char, previous char)` each
/// until it answers. A quote opens where `opens(index, previous char)` allows; within it, `\"`
/// (double quotes) and `''` (single quotes) don't close it. The answer, and whether the text
/// ends within a quote.
fn outside_quotes<R>(
    text: &str,
    opens: impl Fn(usize, char) -> bool,
    mut visit: impl FnMut(usize, char, char) -> Option<R>,
) -> (Option<R>, bool) {
    let mut quote: Option<char> = None;
    let mut prev = ' ';
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match quote {
            Some('"') if c == '\\' => {
                chars.next();
            }
            Some('\'') if c == '\'' && chars.peek().is_some_and(|&(_, next)| next == '\'') => {
                chars.next();
            }
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if (c == '"' || c == '\'') && opens(i, prev) => quote = Some(c),
            None => {
                if let Some(answer) = visit(i, c, prev) {
                    return (Some(answer), false);
                }
            }
        }
        prev = c;
    }
    (None, quote.is_some())
}

/// A key as written: unquoted.
fn key_text(key: &str) -> Result<String, String> {
    match scalar(key)? {
        Yaml::Str(s) => Ok(s),
        Yaml::Null => Ok(String::new()),
        other => Ok(other.as_text().unwrap_or_default()),
    }
}

/// The text before a ` # comment` (outside quotes).
fn strip_comment(text: &str) -> &str {
    let opens = |i, prev| i == 0 || matches!(prev, ' ' | '[' | '{' | ',' | ':');
    let (comment, _) = outside_quotes(text, opens, |i, c, prev| (c == '#' && (prev == ' ' || i == 0)).then_some(i));
    comment.and_then(|i| text.get(..i)).map_or(text, |t| t.trim_end_matches(is_space))
}

fn flow_balanced(text: &str) -> bool {
    let mut depth = 0i64;
    let count = |_, c, _| {
        match c {
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            _ => {}
        }
        None::<()>
    };
    let (_, in_quote) = outside_quotes(text, |_, _| true, count);
    depth <= 0 && !in_quote
}

/// Whether the quote `text` starts with closes in it.
fn quote_closed(text: &str) -> bool {
    let (_, in_quote) = outside_quotes(text, |i, _| i == 0, |_, _, _| Some(()));
    !in_quote
}

/// A scalar, or a `[…]` / `{…}` value.
fn scalar_or_flow(text: &str, depth: usize) -> Result<Yaml, String> {
    let t = trim(text);
    if t.starts_with('[') || t.starts_with('{') {
        let mut f = Flow { chars: t.chars().collect(), at: 0 };
        let v = f.value(depth)?;
        f.space();
        if f.at < f.chars.len() {
            return Err("something follows the closing bracket".into());
        }
        return Ok(v);
    }
    scalar(t)
}

/// A scalar's value: a quoted text, or a plain one read as null, a boolean, a number or a text.
fn scalar(t: &str) -> Result<Yaml, String> {
    let t = trim(t);
    if let Some(inner) = t.strip_prefix('\'') {
        let Some(inner) = inner.strip_suffix('\'') else { return Err("a quote never closes".into()) };
        return Ok(Yaml::Str(inner.replace("''", "'")));
    }
    if let Some(inner) = t.strip_prefix('"') {
        let Some(inner) = inner.strip_suffix('"') else { return Err("a quote never closes".into()) };
        return unescape(inner).map(Yaml::Str);
    }
    Ok(plain(t))
}

fn plain(t: &str) -> Yaml {
    match t {
        "" | "~" | "null" | "Null" | "NULL" => Yaml::Null,
        "true" | "True" | "TRUE" => Yaml::Bool(true),
        "false" | "False" | "FALSE" => Yaml::Bool(false),
        _ => match t.parse::<f64>() {
            Ok(n) if n.is_finite() && looks_numeric(t) => Yaml::Number(n),
            _ => Yaml::Str(t.to_string()),
        },
    }
}

/// Digits with a sign, a point or an exponent: what YAML reads as a number (Rust's `parse` also
/// takes `inf` and `nan`, which YAML writes otherwise).
fn looks_numeric(t: &str) -> bool {
    let body = t.strip_prefix(['-', '+']).unwrap_or(t);
    body.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '.')
        && body.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '-' | '+'))
}

fn unescape(inner: &str) -> Result<String, String> {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some('/') => out.push('/'),
            Some(' ') => out.push(' '),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                let ch =
                    (hex.len() == 4).then(|| u32::from_str_radix(&hex, 16).ok()).flatten().and_then(char::from_u32);
                out.push(ch.ok_or("a `\\u` escape that names no character")?);
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => return Err("a text ends with `\\`".into()),
        }
    }
    Ok(out)
}

/// `[…]` and `{…}`, read character by character.
struct Flow {
    chars: Vec<char>,
    at: usize,
}

impl Flow {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn space(&mut self) {
        while self.peek().is_some_and(|c| is_space(c) || c == '\n') {
            self.at += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Result<Yaml, String> {
        if depth > MAX_DEPTH {
            return Err("nested too deeply".into());
        }
        self.space();
        match self.peek() {
            Some('[') => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.space();
                    if self.peek() == Some(']') {
                        self.at += 1;
                        return Ok(Yaml::List(items));
                    }
                    items.push(self.value(depth + 1)?);
                    self.space();
                    match self.peek() {
                        Some(',') => self.at += 1,
                        Some(']') => {}
                        _ => return Err("a list's items are separated by commas".into()),
                    }
                }
            }
            Some('{') => {
                self.at += 1;
                let mut entries: Vec<(String, Yaml)> = Vec::new();
                loop {
                    self.space();
                    if self.peek() == Some('}') {
                        self.at += 1;
                        return Ok(Yaml::Map(entries));
                    }
                    let key = key_text(&self.token(true))?;
                    self.space();
                    let value = if self.peek() == Some(':') {
                        self.at += 1;
                        self.value(depth + 1)?
                    } else {
                        Yaml::Null
                    };
                    if entries.iter().any(|(k, _)| *k == key) {
                        return Err(format!("the key `{key}` is written twice"));
                    }
                    entries.push((key, value));
                    self.space();
                    match self.peek() {
                        Some(',') => self.at += 1,
                        Some('}') => {}
                        _ => return Err("a map's entries are separated by commas".into()),
                    }
                }
            }
            _ => scalar(&self.token(false)),
        }
    }

    /// A scalar's text, quotes included, up to what ends it.
    fn token(&mut self, key: bool) -> String {
        let start = self.at;
        if let Some(q @ ('"' | '\'')) = self.peek() {
            self.at += 1;
            while let Some(c) = self.peek() {
                self.at += 1;
                let doubled = q == '\'' && c == q && self.peek() == Some(q);
                if (c == '\\' && q == '"') || doubled {
                    self.at += 1;
                } else if c == q {
                    break;
                }
            }
        } else {
            while let Some(c) = self.peek() {
                let ends = c == ',' || c == ']' || c == '}' || (key && c == ':');
                let colon_ends = c == ':' && self.chars.get(self.at + 1).is_none_or(|n| is_space(*n) || *n == '\n');
                if ends || colon_ends {
                    break;
                }
                self.at += 1;
            }
        }
        let text = self.chars.get(start..self.at).map(|s| s.iter().collect::<String>()).unwrap_or_default();
        trim(&text).to_string()
    }
}

/// Write a value as a YAML file's text (a map's keys one per line, with a final newline).
pub fn write(value: &Yaml) -> String {
    let mut out = String::new();
    match value {
        Yaml::Map(m) if !m.is_empty() => write_map(&mut out, m, 0),
        Yaml::List(l) if !l.is_empty() => write_list(&mut out, l, 0),
        other => {
            out.push_str(&inline(other));
            out.push('\n');
        }
    }
    out
}

fn write_map(out: &mut String, m: &[(String, Yaml)], indent: usize) {
    for (k, v) in m {
        let pad = " ".repeat(indent);
        let key = quote_if_needed(k, true);
        match v {
            Yaml::Map(inner) if !inner.is_empty() => {
                let _ = writeln!(out, "{pad}{key}:");
                write_map(out, inner, indent + 2);
            }
            Yaml::List(inner) if !inner.is_empty() => {
                let _ = writeln!(out, "{pad}{key}:");
                write_list(out, inner, indent + 2);
            }
            Yaml::Str(s) if s.contains('\n') && literal_keeps(s) => {
                let _ = writeln!(out, "{pad}{key}: |{}", if s.ends_with('\n') { "" } else { "-" });
                for l in s.trim_end_matches('\n').split('\n') {
                    if l.is_empty() {
                        out.push('\n');
                    } else {
                        let _ = writeln!(out, "{pad}  {l}");
                    }
                }
            }
            Yaml::Null => {
                let _ = writeln!(out, "{pad}{key}:");
            }
            other => {
                let _ = writeln!(out, "{pad}{key}: {}", inline(other));
            }
        }
    }
}

fn write_list(out: &mut String, l: &[Yaml], indent: usize) {
    let pad = " ".repeat(indent);
    for item in l {
        match item {
            Yaml::Map(inner) if !inner.is_empty() => {
                // `- first: …`, the other keys under it.
                let mut text = String::new();
                write_map(&mut text, inner, indent + 2);
                let text = text.get(indent + 2..).unwrap_or(&text);
                let _ = write!(out, "{pad}- {text}");
            }
            Yaml::List(inner) if !inner.is_empty() => {
                let _ = writeln!(out, "{pad}-");
                write_list(out, inner, indent + 2);
            }
            other => {
                let _ = writeln!(out, "{pad}- {}", inline(other));
            }
        }
    }
}

/// Whether a text with line breaks reads back the same as a literal block (`|`); else it is
/// written double-quoted. A block can't keep white space at a line's start before the first
/// (it would set the indent), at a line's end, a line of nothing but spaces, more than one
/// final line break, or a control character.
fn literal_keeps(s: &str) -> bool {
    let body = s.strip_suffix('\n').unwrap_or(s);
    !body.is_empty()
        && !body.starts_with(char::is_whitespace)
        && !body.ends_with('\n')
        && body.split('\n').all(|l| !l.ends_with(char::is_whitespace))
        && !s.chars().any(|c| c.is_control() && c != '\n')
}

/// A value on one line: scalars, and `[…]` / `{…}` for lists and maps.
fn inline(v: &Yaml) -> String {
    match v {
        Yaml::Null => "null".into(),
        Yaml::Bool(b) => b.to_string(),
        Yaml::Number(n) => number_text(*n),
        Yaml::Str(s) => quote_if_needed(s, false),
        Yaml::List(l) => format!("[{}]", l.iter().map(inline).collect::<Vec<_>>().join(", ")),
        Yaml::Map(m) => format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{}: {}", quote_if_needed(k, true), inline(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// `s` bare when YAML reads it back as the same text, else quoted: single quotes when it fits
/// on a line, double quotes with escapes otherwise.
pub fn quote_if_needed(s: &str, key: bool) -> String {
    let special_start = s.starts_with([
        '-', '?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`', ' ',
    ]);
    let bare = !s.is_empty()
        && !special_start
        // White space around a text is kept by quotes only; a control character needs them.
        && !s.starts_with(char::is_whitespace)
        && !s.ends_with(char::is_whitespace)
        && !s.contains(char::is_control)
        && !s.ends_with([' ', ':'])
        && !s.contains(": ")
        && !s.contains(" #")
        && !s.contains(['\n', '\r', '\t'])
        && !(key && s.contains(['[', ']', '{', '}', ',']))
        && matches!(plain(s), Yaml::Str(_));
    if bare {
        return s.to_string();
    }
    if !s.contains(['\n', '\r', '\t', '\\']) && s.chars().all(|c| !c.is_control()) {
        return format!("'{}'", s.replace('\'', "''"));
    }
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: &str) -> Yaml {
        Yaml::Str(t.into())
    }

    /// A quote escaped within a quoted text (`''`, `\"`) doesn't end it: a ` #` after it is
    /// the text's, not a comment (found by fuzzing).
    #[test]
    fn an_escaped_quote_keeps_its_text_whole() {
        let y = parse("a: 'l''été #1' # c\nb: \"il dit \\\"oui\\\" #2\"\nc: [ 'x'' #', \"]\" ]").unwrap();
        assert_eq!(y.get("a"), Some(&s("l'été #1")));
        assert_eq!(y.get("b"), Some(&s("il dit \"oui\" #2")));
        assert_eq!(y.get("c"), Some(&Yaml::List(vec![s("x' #"), s("]")])));
        // A key twice is refused on one line as on several (written back, it could not be read).
        assert!(parse("a: {'': 1, '': 2}").is_err());
    }

    /// White space other than spaces and tabs is part of a value, and what Pyrite writes reads
    /// back the same: a French text ending in a no-break space, a control character (found by
    /// fuzzing: a property edited elsewhere in the note lost them).
    #[test]
    fn an_empty_value_too_deep_is_refused_as_its_written_form_would_be() {
        // `-` and `key:` hold a null a level deeper: past the limit, it is refused whichever
        // way it is written.
        for n in [MAX_DEPTH, MAX_DEPTH + 1] {
            for text in ["- ".repeat(n) + "-", "- ".repeat(n) + "k:", "- ".repeat(n) + "- null"] {
                assert!(parse(&text).is_err(), "{n} {text}");
            }
        }
        let fits = "- ".repeat(MAX_DEPTH - 1) + "-";
        let v = parse(&fits).unwrap();
        assert_eq!(parse(&write(&v)).unwrap(), v);
    }

    #[test]
    fn white_space_around_a_value_survives_writing() {
        assert_eq!(parse("a: x\u{a0}").unwrap().get("a"), Some(&s("x\u{a0}")));
        assert_eq!(parse("a: '\u{b}'  # c").unwrap().get("a"), Some(&s("\u{b}")));
        let texts = ["\u{a0}Note", "Époque\u{202f}", "\u{b}", "\u{c}|", "tn\"\u{b}", " x", "\u{85}"];
        // Several lines: a block (`|`) keeps them unless white space or a control character
        // is where it can't.
        let lines = [" y\nz\n", "a\n\n", "a  \nb", "a\n  \nb", "\tcode\n", "a\n\tb", "a\nb\n", "a\n\nb", "\n", "\n\n"];
        for text in texts.into_iter().chain(lines) {
            let v = Yaml::Map(vec![("k".into(), s(text))]);
            let written = write(&v);
            assert_eq!(parse(&written).unwrap(), v, "{written}");
        }
    }

    #[test]
    fn a_base_file_reads() {
        let text = r#"filters:
  or:
    - file.hasTag("tag")
    - and:
        - file.hasTag("book")
        - file.hasLink("Textbook")
formulas:
  formatted_price: 'if(price, price.toFixed(2) + " dollars")'
  ppu: "(price / age).toFixed(2)"
properties:
  status:
    displayName: Status
views:
  - type: table
    name: "My table"
    limit: 10
    groupBy:
      property: note.age
      direction: DESC
    order:
      - file.name
      - formula.ppu # a comment
    columnSize: {file.name: 200, note.age: 80}
"#;
        let y = parse(text).unwrap();
        let or = y.get("filters").unwrap().get("or").unwrap().as_list();
        assert_eq!(or[0], s("file.hasTag(\"tag\")"));
        assert_eq!(or[1].get("and").unwrap().as_list().len(), 2);
        assert_eq!(
            y.get("formulas").unwrap().get("formatted_price"),
            Some(&s("if(price, price.toFixed(2) + \" dollars\")"))
        );
        assert_eq!(y.get("formulas").unwrap().get("ppu"), Some(&s("(price / age).toFixed(2)")));
        let view = &y.get("views").unwrap().as_list()[0];
        assert_eq!(view.get("limit"), Some(&Yaml::Number(10.0)));
        assert_eq!(view.get("name"), Some(&s("My table")));
        assert_eq!(view.get("order").unwrap().as_list(), &[s("file.name"), s("formula.ppu")]);
        assert_eq!(view.get("columnSize").unwrap().get("note.age"), Some(&Yaml::Number(80.0)));
        assert_eq!(view.get("groupBy").unwrap().get("direction"), Some(&s("DESC")));
        // Written and read again: the same value.
        assert_eq!(parse(&write(&y)).unwrap(), y);
    }

    #[test]
    fn scalars_lists_and_blocks() {
        let y = parse("a: [1, 'b, c', {x: y}]\nb:\n- one\n- two\nc: |\n  line 1\n\n  line 2\nd: >-\n  folded\n  text\ne: ~\nf: \"tab\\tx\"\ng: 'it''s'\nh: 12:30\n").unwrap();
        assert_eq!(
            y.get("a").unwrap().as_list(),
            &[Yaml::Number(1.0), s("b, c"), Yaml::Map(vec![("x".into(), s("y"))])]
        );
        assert_eq!(y.get("b").unwrap().as_list(), &[s("one"), s("two")]);
        assert_eq!(y.get("c"), Some(&s("line 1\n\nline 2\n")));
        assert_eq!(y.get("d"), Some(&s("folded text")));
        assert_eq!(y.get("e"), Some(&Yaml::Null));
        assert_eq!(y.get("f"), Some(&s("tab\tx")));
        assert_eq!(y.get("g"), Some(&s("it's")));
        assert_eq!(y.get("h"), Some(&s("12:30")));
        assert_eq!(parse(&write(&y)).unwrap(), y);
        assert_eq!(parse("").unwrap(), Yaml::Null);
        assert_eq!(parse("- - a\n  - b\n- c").unwrap(), Yaml::List(vec![Yaml::List(vec![s("a"), s("b")]), s("c")]));
    }

    #[test]
    fn texts_that_would_read_otherwise_are_quoted() {
        for t in ["true", "12", "", "a: b", "# x", "- y", " lead", "x #y", "null", "[a]", "it's", "line\nbreak", "1e3"]
        {
            let y = Yaml::Map(vec![("k".into(), s(t))]);
            assert_eq!(parse(&write(&y)).unwrap(), y, "{t:?}");
        }
        assert_eq!(quote_if_needed("file.name", false), "file.name");
        assert_eq!(quote_if_needed("status != \"done\"", false), "status != \"done\"");
    }

    #[test]
    fn hostile_texts_are_errors() {
        for bad in ["a: [1, 2", "a: 'open", "a: 1\na: 2", "\ta: 1", "a:\n  b: 1\n c: 2", "k: \"\\u12\""] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        let deep = "[".repeat(1000) + &"]".repeat(1000);
        assert!(parse(&deep).is_err());
        let nested: String = (0..200).map(|i| format!("{}k{i}:\n", " ".repeat(i * 2))).collect();
        assert!(parse(&nested).is_err());
        for junk in ["- : :", ":", "-", "{a: [}, ]", "'''", "a: |\n", "? x", "- - - -"] {
            let _ = parse(junk);
        }
    }
}
