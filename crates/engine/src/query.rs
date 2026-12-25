//! The search language of the search pane (`search.global`). Terms side by side must all match;
//! `OR` between them makes either enough; `( … )` groups; `-` excludes a term or a group.
//! A term is a word, a `"quoted phrase"` or a `/regular expression/`, alone or under an
//! operator:
//!
//! - `file:` (the note's name), `path:` (its vault path), `content:` (its text), `tag:` (`tag:#x`
//!   also finds `#x/y`);
//! - `line:(…)`, `block:(…)` (a paragraph), `section:(…)` (from a heading to the next): the
//!   whole group matches inside one line, block or section;
//! - `task:`, `task-todo:`, `task-done:`: inside one task line (any, unchecked, checked);
//! - `match-case:`, `ignore-case:`: case for the terms under it;
//! - `[property]` (the note has it) and `[property:value]` (its value matches the term).
//!
//! Bare words look in the text. Case is ignored unless asked. The grammar follows the search
//! syntax Obsidian 1.8.10 documents (feature names only); the code is ours.

use std::collections::BTreeMap;

use pyrite_model::PropValue;

/// Most hits highlighted on a line.
const MAX_HITS: usize = 64;
/// Most terms in a query.
pub const MAX_TERMS: usize = 32;
/// Deepest nesting of groups and operators.
pub const MAX_DEPTH: usize = 16;
/// Longest regular expression, in bytes.
pub const MAX_REGEX: usize = 512;
/// Most memory a compiled regular expression may take.
const REGEX_SIZE: usize = 1 << 20;

/// A regular expression (the `regex` crate's syntax) compiled within Pyrite's limits: at most
/// [`MAX_REGEX`] bytes, and a megabyte of memory once compiled, as a hostile
/// pattern can ask for a lot. The search pane's `/…/` terms and the keymaps' searches both
/// build theirs here.
pub fn regex(pattern: &str, case_insensitive: bool) -> Result<regex::Regex, String> {
    if pattern.len() > MAX_REGEX {
        return Err(format!("a regular expression is longer than {MAX_REGEX} bytes"));
    }
    regex::RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive)
        .size_limit(REGEX_SIZE)
        .dfa_size_limit(REGEX_SIZE)
        .build()
        .map_err(|e| format!("/{pattern}/ is not a valid regular expression: {e}"))
}

/// Where a term looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The note's text.
    Content,
    /// Its vault path.
    Path,
    /// Its file name.
    File,
    /// One of its tags.
    Tag,
}

/// Which lines `task:` operators look at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
    /// Every task.
    Any,
    /// Those to do.
    Todo,
    /// Those done.
    Done,
}

/// The pieces of text a scoped group must match within one of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// `line:`
    Line,
    /// `block:`
    Block,
    /// `section:`
    Section,
    /// `task:`, `task-todo:`, `task-done:`
    Task(TaskKind),
}

/// What a term looks for.
#[derive(Clone, Debug)]
pub enum Pat {
    /// A word or phrase (lowercased already when the case is ignored).
    Text(String),
    /// `/pattern/`
    Regex(regex::Regex),
}

/// A parsed query expression.
#[derive(Clone, Debug)]
pub enum Expr {
    /// Every one of these (words side by side).
    And(Vec<Expr>),
    /// One of these (`OR`).
    Or(Vec<Expr>),
    /// Not this (`-`).
    Not(Box<Expr>),
    /// A word, a phrase or a pattern, and where to look for it.
    #[allow(missing_docs)]
    Term { field: Field, pat: Pat, compare: Compare },
    /// The group must match inside one unit of the text.
    Within(Unit, Box<Expr>),
    /// `[name]` or `[name:value]`.
    #[allow(missing_docs)]
    Property { name: String, value: Option<Box<Expr>> },
}

/// How a text term is compared with the text: case aside or not, accents aside or not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Compare {
    /// `A` isn't `a`.
    pub case_sensitive: bool,
    /// `é`, `è`, `ê` and `e` are the same letter (Settings of the search pane, as Obsidian
    /// 1.15.1's Ignore Diacritics): accents and other combining marks are left out.
    pub ignore_accents: bool,
}

impl Compare {
    /// Case as written, accents aside or not.
    pub fn case(case_sensitive: bool) -> Compare {
        Compare { case_sensitive, ignore_accents: false }
    }

    /// The text as compared.
    ///
    /// An ASCII character has no accent and one lower case: it is folded at once, and a text
    /// all in ASCII in one pass (character by character, through a buffer, every search read
    /// the vault twice as slowly: 26 ms → 50 for 20,000 notes, from 2026-11-20 to 12-12).
    fn fold(self, s: &str) -> String {
        if s.is_ascii() {
            return if self.case_sensitive { s.to_string() } else { s.to_ascii_lowercase() };
        }
        let mut out = String::with_capacity(s.len());
        let mut buf = Vec::new();
        for c in s.chars() {
            if c.is_ascii() {
                out.push(if self.case_sensitive { c } else { c.to_ascii_lowercase() });
                continue;
            }
            self.fold_char(c, &mut buf);
            out.extend(buf.iter());
        }
        out
    }

    /// The characters `c` is compared as, in `out` (none for an accent written apart).
    fn fold_char(self, c: char, out: &mut Vec<char>) {
        out.clear();
        let mut push = |c: char| {
            if self.case_sensitive {
                out.push(c);
            } else {
                out.extend(c.to_lowercase());
            }
        };
        if self.ignore_accents {
            unicode_normalization::char::decompose_canonical(c, |d| {
                if !unicode_normalization::char::is_combining_mark(d) {
                    push(d);
                }
            });
        } else {
            push(c);
        }
    }

    /// Whether the text is compared as written.
    fn exact(self) -> bool {
        self.case_sensitive && !self.ignore_accents
    }
}

/// `text` as a loose search compares it: lowercase, accents aside (the settings' search).
pub fn loose(text: &str) -> String {
    Compare { case_sensitive: false, ignore_accents: true }.fold(text)
}

/// A parsed query.
#[derive(Clone, Debug)]
pub struct Query {
    /// What it asks.
    pub expr: Expr,
    /// How its texts are compared.
    pub compare: Compare,
    /// Why part of the query was not understood (e.g. an invalid regular expression), if so.
    pub error: Option<String>,
}

/// What a note offers to a query.
pub struct Candidate<'a> {
    /// Its path in the vault.
    pub path: &'a str,
    /// Its name.
    pub name: &'a str,
    /// Its text, without its properties.
    pub text: &'a str,
    /// Its tags.
    pub tags: &'a [String],
    /// Its properties.
    pub properties: &'a BTreeMap<String, PropValue>,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Open,
    Close,
    Or,
    Minus,
    /// `name:` before a term or group.
    Op(String),
    /// `[name]` or `[name:value]` (value raw).
    Prop(String, Option<String>),
    Phrase(String),
    Regex(String),
    Word(String),
}

fn tokenize(q: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut rest = q;
    let mut budget = MAX_TERMS.saturating_mul(4);
    loop {
        rest = rest.trim_start();
        let Some(c) = rest.chars().next() else { break };
        budget = budget.saturating_sub(1);
        if budget == 0 {
            break;
        }
        let step = c.len_utf8();
        let after = rest.get(step..).unwrap_or("");
        match c {
            '(' => {
                out.push(Tok::Open);
                rest = after;
            }
            ')' => {
                out.push(Tok::Close);
                rest = after;
            }
            '-' if !after.is_empty() && !after.starts_with(char::is_whitespace) => {
                out.push(Tok::Minus);
                rest = after;
            }
            '"' => {
                let (inside, next) = until(after, '"');
                out.push(Tok::Phrase(inside.to_string()));
                rest = next;
            }
            '/' if after.contains('/') => {
                let (inside, next) = regex_body(after);
                out.push(Tok::Regex(inside));
                rest = next;
            }
            '[' if after.contains(']') => {
                let (inside, next) = until(after, ']');
                let (name, value) = match inside.split_once(':') {
                    Some((n, v)) => (n.trim().to_string(), Some(v.trim().to_string())),
                    None => (inside.trim().to_string(), None),
                };
                out.push(Tok::Prop(name, value));
                rest = next;
            }
            _ => {
                let end = rest.find(|ch: char| ch.is_whitespace() || ch == '(' || ch == ')').unwrap_or(rest.len());
                let word = rest.get(..end).unwrap_or("");
                rest = rest.get(end..).unwrap_or("");
                if word == "OR" {
                    out.push(Tok::Or);
                } else if let Some(op) = word.strip_suffix(':').filter(|op| is_operator(op)) {
                    out.push(Tok::Op(op.to_string()));
                } else if let Some((op, term)) = word.split_once(':').filter(|(op, _)| is_operator(op)) {
                    out.push(Tok::Op(op.to_string()));
                    // `path:"a b"` and `path:/re/` were cut at the first space: take them whole.
                    let tail = term.len().saturating_add(rest.len());
                    let from = q.len().saturating_sub(tail);
                    rest = q.get(from..).unwrap_or("");
                } else {
                    out.push(Tok::Word(word.to_string()));
                }
            }
        }
    }
    out
}

fn is_operator(op: &str) -> bool {
    matches!(
        op,
        "file"
            | "path"
            | "content"
            | "tag"
            | "line"
            | "block"
            | "section"
            | "task"
            | "task-todo"
            | "task-done"
            | "match-case"
            | "ignore-case"
    )
}

/// The text up to `end` (or the rest) and what follows `end`.
fn until(s: &str, end: char) -> (&str, &str) {
    match s.find(end) {
        Some(i) => (s.get(..i).unwrap_or(""), s.get(i.saturating_add(end.len_utf8())..).unwrap_or("")),
        None => (s, ""),
    }
}

/// A regular expression's body up to the closing `/` (`\/` stays inside).
fn regex_body(s: &str) -> (String, &str) {
    let mut body = String::new();
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        if c == '/' && !escaped {
            return (body, s.get(i.saturating_add(1)..).unwrap_or(""));
        }
        escaped = c == '\\' && !escaped;
        body.push(c);
    }
    (body, "")
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    terms: usize,
    error: Option<String>,
}

#[derive(Clone, Copy)]
struct Scope {
    field: Field,
    compare: Compare,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn bump(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.at).cloned();
        self.at = self.at.saturating_add(1);
        t
    }

    fn or(&mut self, sc: Scope) -> Expr {
        let mut alts = vec![self.and(sc)];
        while self.peek() == Some(&Tok::Or) {
            self.bump();
            alts.push(self.and(sc));
        }
        if alts.len() == 1 { alts.pop().unwrap_or(Expr::And(Vec::new())) } else { Expr::Or(alts) }
    }

    fn and(&mut self, sc: Scope) -> Expr {
        let mut all = Vec::new();
        while let Some(t) = self.peek() {
            if matches!(t, Tok::Or | Tok::Close) {
                break;
            }
            if let Some(e) = self.unary(sc) {
                all.push(e);
            }
        }
        if all.len() == 1 { all.pop().unwrap_or(Expr::And(Vec::new())) } else { Expr::And(all) }
    }

    fn unary(&mut self, sc: Scope) -> Option<Expr> {
        if self.peek() == Some(&Tok::Minus) {
            self.bump();
            return self.unary(sc).map(|e| Expr::Not(Box::new(e)));
        }
        self.primary(sc)
    }

    /// One term or group; `None` for something empty (skipped).
    fn primary(&mut self, sc: Scope) -> Option<Expr> {
        if sc.depth >= MAX_DEPTH {
            self.at = self.toks.len();
            self.error = Some(format!("the query nests more than {MAX_DEPTH} levels deep"));
            return None;
        }
        let inner = Scope { depth: sc.depth.saturating_add(1), ..sc };
        match self.bump()? {
            Tok::Open => {
                let e = self.or(inner);
                if self.peek() == Some(&Tok::Close) {
                    self.bump();
                }
                Some(e)
            }
            Tok::Close | Tok::Or | Tok::Minus => None,
            Tok::Op(op) => match op.as_str() {
                "file" => self.primary(Scope { field: Field::File, ..inner }),
                "path" => self.primary(Scope { field: Field::Path, ..inner }),
                "content" => self.primary(Scope { field: Field::Content, ..inner }),
                "tag" => self.primary(Scope { field: Field::Tag, ..inner }),
                "match-case" => {
                    self.primary(Scope { compare: Compare { case_sensitive: true, ..inner.compare }, ..inner })
                }
                "ignore-case" => {
                    self.primary(Scope { compare: Compare { case_sensitive: false, ..inner.compare }, ..inner })
                }
                other => {
                    let unit = match other {
                        "line" => Unit::Line,
                        "block" => Unit::Block,
                        "section" => Unit::Section,
                        "task-todo" => Unit::Task(TaskKind::Todo),
                        "task-done" => Unit::Task(TaskKind::Done),
                        _ => Unit::Task(TaskKind::Any),
                    };
                    let body = self.primary(Scope { field: Field::Content, ..inner });
                    Some(Expr::Within(unit, Box::new(body.unwrap_or(Expr::And(Vec::new())))))
                }
            },
            Tok::Prop(name, value) => {
                if name.is_empty() {
                    return None;
                }
                let value = value.filter(|v| !v.is_empty()).map(|v| {
                    let mut sub = Parser { toks: tokenize(&v), at: 0, terms: self.terms, error: None };
                    let e = sub.or(Scope { field: Field::Content, ..inner });
                    self.terms = sub.terms;
                    if self.error.is_none() {
                        self.error = sub.error;
                    }
                    Box::new(e)
                });
                Some(Expr::Property { name: name.to_lowercase(), value })
            }
            Tok::Phrase(t) | Tok::Word(t) => self.term(sc, Pat::Text(t)),
            Tok::Regex(r) => match regex(&r, !sc.compare.case_sensitive) {
                Ok(re) => self.term(sc, Pat::Regex(re)),
                Err(e) => {
                    self.error = Some(e);
                    None
                }
            },
        }
    }

    fn term(&mut self, sc: Scope, pat: Pat) -> Option<Expr> {
        if self.terms >= MAX_TERMS {
            return None;
        }
        let pat = match pat {
            Pat::Text(t) => {
                let t = if sc.field == Field::Tag { t.trim_start_matches('#').to_string() } else { t };
                if t.is_empty() {
                    return None;
                }
                Pat::Text(sc.compare.fold(&t))
            }
            re => re,
        };
        self.terms = self.terms.saturating_add(1);
        Some(Expr::Term { field: sc.field, pat, compare: sc.compare })
    }
}

/// Where `query` occurs in `text`, as byte ranges of `text`, not overlapping. Without case or
/// accents, the characters are compared folded one by one on the text itself: folding the whole
/// line first moves the offsets after a character whose fold is longer (`İ`, `é` apart).
pub fn occurrences(text: &str, query: &str, compare: Compare) -> Vec<(usize, usize)> {
    if compare.exact() {
        return text.match_indices(query).map(|(i, m)| (i, i + m.len())).collect();
    }
    let want: Vec<char> = compare.fold(query).chars().collect();
    if want.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut from = 0usize;
    for (start, _) in text.char_indices() {
        if start < from {
            continue;
        }
        let mut got = 0usize;
        let mut end = None;
        let mut folded = Vec::new();
        for (j, c) in text.get(start..).unwrap_or("").char_indices() {
            compare.fold_char(c, &mut folded);
            if got == 0 && folded.is_empty() {
                // An accent written apart doesn't start a match.
                break;
            }
            for &lc in &folded {
                if want.get(got) == Some(&lc) {
                    got += 1;
                } else {
                    got = usize::MAX;
                    break;
                }
            }
            if got == usize::MAX || got > want.len() {
                break;
            }
            if got == want.len() {
                end = Some(start + j + c.len_utf8());
                break;
            }
        }
        if let Some(end) = end {
            out.push((start, end));
            from = end;
        }
    }
    out
}

impl Pat {
    fn found(&self, hay: &str, compare: Compare) -> bool {
        match self {
            Pat::Text(t) if compare.exact() => hay.contains(t.as_str()),
            Pat::Text(t) => compare.fold(hay).contains(t.as_str()),
            Pat::Regex(re) => re.is_match(hay),
        }
    }
}

/// The text's units: lines, blocks (paragraphs between blank lines), sections (from a heading
/// to the next), or task lines (their text after the checkbox).
fn units(text: &str, unit: Unit) -> Vec<&str> {
    match unit {
        Unit::Line => text.lines().collect(),
        Unit::Block => {
            split_at_lines(text, |l, _| l.trim().is_empty()).into_iter().filter(|b| !b.trim().is_empty()).collect()
        }
        Unit::Section => split_at_lines(text, |l, first| !first && is_heading(l)),
        Unit::Task(kind) => text.lines().filter_map(|l| task_text(l, kind)).collect(),
    }
}

fn is_heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&hashes) && line.get(hashes..).is_some_and(|r| r.is_empty() || r.starts_with(' '))
}

/// Cut `text` before every line `cut` says starts a new piece (it gets whether it is the first).
fn split_at_lines(text: &str, cut: impl Fn(&str, bool) -> bool) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut pos = 0usize;
    for line in text.split_inclusive('\n') {
        if cut(line.trim_end_matches(['\n', '\r']), pos == 0) && pos > start {
            out.push(text.get(start..pos).unwrap_or(""));
            start = pos;
        }
        pos = pos.saturating_add(line.len());
    }
    out.push(text.get(start..).unwrap_or(""));
    out
}

/// A task line's text after its checkbox, if it is a task of that kind.
fn task_text(line: &str, kind: TaskKind) -> Option<&str> {
    let t = line.trim_start();
    let t = t.strip_prefix(['-', '*', '+']).or_else(|| {
        let digits = t.bytes().take_while(u8::is_ascii_digit).count();
        t.get(digits..).filter(|_| digits > 0).and_then(|r| r.strip_prefix(['.', ')']))
    })?;
    let t = t.strip_prefix(' ')?;
    let mark = t.get(..3)?;
    let mut chars = mark.chars();
    let (open, mid, close) = (chars.next()?, chars.next()?, chars.next()?);
    if open != '[' || close != ']' {
        return None;
    }
    let done = mid != ' ';
    let wanted = match kind {
        TaskKind::Any => true,
        TaskKind::Todo => !done,
        TaskKind::Done => done,
    };
    wanted.then(|| t.get(3..).unwrap_or("").trim_start())
}

/// What an expression is evaluated against: the note and the slice of its text in scope.
struct Ctx<'a> {
    c: &'a Candidate<'a>,
    text: &'a str,
}

impl Expr {
    fn eval(&self, cx: &Ctx) -> bool {
        match self {
            Expr::And(all) => all.iter().all(|e| e.eval(cx)),
            Expr::Or(any) => any.iter().any(|e| e.eval(cx)),
            Expr::Not(e) => !e.eval(cx),
            Expr::Term { field, pat, compare } => match field {
                Field::Content => pat.found(cx.text, *compare),
                Field::Path => pat.found(cx.c.path, *compare),
                Field::File => pat.found(cx.c.name, *compare),
                Field::Tag => cx.c.tags.iter().any(|tag| match pat {
                    Pat::Text(t) => {
                        let tag = compare.fold(tag);
                        tag == *t || tag.strip_prefix(t.as_str()).is_some_and(|r| r.starts_with('/'))
                    }
                    Pat::Regex(re) => re.is_match(tag),
                }),
            },
            Expr::Within(unit, e) => units(cx.text, *unit).into_iter().any(|u| e.eval(&Ctx { c: cx.c, text: u })),
            Expr::Property { name, value } => {
                let found = cx.c.properties.iter().find(|(k, _)| k.to_lowercase() == *name);
                match (found, value) {
                    (None, _) => false,
                    (Some(_), None) => true,
                    (Some((_, v)), Some(e)) => e.eval(&Ctx { c: cx.c, text: &v.text() }),
                }
            }
        }
    }

    /// Whether the expression has a term that must be present (not only exclusions).
    fn positive(&self) -> bool {
        match self {
            Expr::And(all) => all.iter().any(Expr::positive),
            Expr::Or(any) => !any.is_empty() && any.iter().all(Expr::positive),
            Expr::Not(_) => false,
            Expr::Term { .. } | Expr::Property { .. } => true,
            Expr::Within(_, e) => e.positive(),
        }
    }

    /// The text patterns that are looked for (not excluded), for highlighting.
    fn content_pats<'a>(&'a self, out: &mut Vec<(&'a Pat, Compare)>) {
        match self {
            Expr::And(v) | Expr::Or(v) => v.iter().for_each(|e| e.content_pats(out)),
            Expr::Not(_) | Expr::Property { .. } => {}
            Expr::Term { field: Field::Content, pat, compare } => out.push((pat, *compare)),
            Expr::Term { .. } => {}
            Expr::Within(_, e) => e.content_pats(out),
        }
    }

    fn name_pats<'a>(&'a self, out: &mut Vec<(&'a Pat, Compare)>) {
        match self {
            Expr::And(v) | Expr::Or(v) => v.iter().for_each(|e| e.name_pats(out)),
            Expr::Not(_) | Expr::Property { .. } => {}
            Expr::Term { field: Field::Content | Field::File, pat, compare } => out.push((pat, *compare)),
            Expr::Term { .. } => {}
            Expr::Within(_, e) => e.name_pats(out),
        }
    }
}

impl Expr {
    fn explain(&self) -> serde_json::Value {
        use serde_json::json;
        let group = |op: &str, items: &[Expr]| match items {
            [one] => one.explain(),
            _ => json!({"op": op, "children": items.iter().map(Expr::explain).collect::<Vec<_>>()}),
        };
        match self {
            Expr::And(items) => group("all", items),
            Expr::Or(items) => group("any", items),
            Expr::Not(e) => json!({"op": "not", "children": [e.explain()]}),
            Expr::Term { field, pat, compare } => {
                let op = match field {
                    Field::Content => "text",
                    Field::Path => "path",
                    Field::File => "file",
                    Field::Tag => "tag",
                };
                let value = match pat {
                    Pat::Text(t) => format!("\"{t}\""),
                    Pat::Regex(r) => format!("/{}/", r.as_str()),
                };
                let mut term = json!({"op": op, "value": value, "caseSensitive": compare.case_sensitive});
                if compare.ignore_accents
                    && let Some(o) = term.as_object_mut()
                {
                    o.insert("ignoreAccents".into(), json!(true));
                }
                term
            }
            Expr::Within(unit, e) => {
                let op = match unit {
                    Unit::Line => "line",
                    Unit::Block => "block",
                    Unit::Section => "section",
                    Unit::Task(TaskKind::Any) => "task",
                    Unit::Task(TaskKind::Todo) => "taskTodo",
                    Unit::Task(TaskKind::Done) => "taskDone",
                };
                json!({"op": op, "children": [e.explain()]})
            }
            Expr::Property { name, value } => {
                let children: Vec<serde_json::Value> = value.iter().map(|v| v.explain()).collect();
                json!({"op": "property", "name": name, "children": children})
            }
        }
    }
}

impl Query {
    /// Read a query. It never fails: a search answers while it is being typed, so what isn't understood
    /// is told in `error` and the rest is searched.
    pub fn parse(q: &str, case_sensitive: bool) -> Query {
        Query::parse_with(q, Compare::case(case_sensitive))
    }

    /// [`Query::parse`], its text terms compared as `compare` says (`match-case:` and
    /// `ignore-case:` still change the case).
    pub fn parse_with(q: &str, compare: Compare) -> Query {
        let mut p = Parser { toks: tokenize(q), at: 0, terms: 0, error: None };
        let sc = Scope { field: Field::Content, compare, depth: 0 };
        let mut alts = Vec::new();
        // A stray `)` ends `or` early: skip it and go on.
        while p.at < p.toks.len() {
            alts.push(p.or(sc));
            if p.peek() == Some(&Tok::Close) {
                p.bump();
            }
        }
        let expr = if alts.len() == 1 { alts.pop().unwrap_or(Expr::And(Vec::new())) } else { Expr::And(alts) };
        Query { expr, compare, error: p.error }
    }

    /// The query as a tree a window puts in words (Obsidian's "Explain search term"): each
    /// node an `op` (`all`, `any`, `not`; a term's `text`, `path`, `file`, `tag`; a scope's
    /// `line`, `block`, `section`, `task`, `taskTodo`, `taskDone`; `property` with its `name`),
    /// a term's `value` (`"words"` or `/regex/`) and `caseSensitive`, a group's `children`.
    pub fn explain(&self) -> serde_json::Value {
        self.expr.explain()
    }

    /// Whether the query looks for nothing (empty, or only exclusions).
    pub fn is_empty(&self) -> bool {
        !self.expr.positive()
    }

    /// Whether a note matches.
    pub fn matches(&self, c: &Candidate) -> bool {
        !self.is_empty() && self.expr.eval(&Ctx { c, text: c.text })
    }

    /// The byte ranges of `line` the looked-for text terms hit (for highlighting), sorted.
    pub fn hits(&self, line: &str) -> Vec<(usize, usize)> {
        self.hits_at_most(line, MAX_HITS)
    }

    /// Every place of `line` the text terms hit, not overlapping, sorted: what a replace
    /// changes. `None`: the line holds a hit that can't be placed (lowercasing it changed its
    /// length, see [`Query::hits`]), or a place that isn't between two characters.
    pub fn spans(&self, line: &str) -> Option<Vec<(usize, usize)>> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (a, b) in self.hits_at_most(line, usize::MAX) {
            if a == b || !line.is_char_boundary(a) || !line.is_char_boundary(b) {
                return None;
            }
            if out.last().is_none_or(|last| last.1 <= a) {
                out.push((a, b));
            }
        }
        Some(out)
    }

    fn hits_at_most(&self, line: &str, max: usize) -> Vec<(usize, usize)> {
        let mut pats = Vec::new();
        self.expr.content_pats(&mut pats);
        let mut out = Vec::new();
        for (pat, compare) in pats {
            match pat {
                Pat::Regex(re) => {
                    out.extend(re.find_iter(line).filter(|m| !m.is_empty()).take(max).map(|m| (m.start(), m.end())));
                }
                Pat::Text(t) => {
                    let hay = compare.fold(line);
                    // Folding can change byte lengths: then the hits are placed character by
                    // character in the line as written.
                    if compare.ignore_accents || hay.len() != line.len() {
                        out.extend(occurrences(line, t, compare).into_iter().take(max));
                        continue;
                    }
                    out.extend(hay.match_indices(t.as_str()).take(max).map(|(i, m)| (i, i.saturating_add(m.len()))));
                }
            }
            if out.len() > max {
                break;
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Whether the query has text to look for in the note (else every match is the note).
    pub fn has_content_terms(&self) -> bool {
        let mut pats = Vec::new();
        self.expr.content_pats(&mut pats);
        !pats.is_empty()
    }

    /// Whether it is words and nothing else, side by side: no operator, no exclusion, no `OR`, no pattern. (Quotes
    /// aren't seen here: a phrase is words too.)
    pub fn is_only_words(&self) -> bool {
        fn only(e: &Expr) -> bool {
            match e {
                Expr::And(all) => all.iter().all(only),
                Expr::Term { field: Field::Content, pat: Pat::Text(_), .. } => true,
                _ => false,
            }
        }
        self.error.is_none() && !self.is_empty() && only(&self.expr)
    }

    /// Whether a looked-for word is in the note's name (such notes rank first).
    pub fn names_match(&self, name: &str) -> bool {
        let mut pats = Vec::new();
        self.expr.name_pats(&mut pats);
        pats.iter().any(|(p, cs)| p.found(name, *cs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note<'a>(text: &'a str, tags: &'a [String], props: &'a BTreeMap<String, PropValue>) -> Candidate<'a> {
        Candidate { path: "work/Plan.md", name: "Plan", text, tags, properties: props }
    }

    /// ASCII is folded at once (the text all in ASCII, or each ASCII character of the rest):
    /// the same as character by character, for each way of comparing.
    #[test]
    fn ascii_folds_as_every_character_does() {
        let slow = |c: Compare, s: &str| {
            let mut buf = Vec::new();
            s.chars().fold(String::new(), |mut out, ch| {
                c.fold_char(ch, &mut buf);
                out.extend(buf.iter());
                out
            })
        };
        for text in ["Hello World 42 [[Link]]", "Été à Noël, ÇA VA", "e\u{301}t\u{e9} ΣΑΣ İstanbul", ""] {
            for (case_sensitive, ignore_accents) in [(false, false), (true, false), (false, true), (true, true)] {
                let c = Compare { case_sensitive, ignore_accents };
                assert_eq!(c.fold(text), slow(c, text), "{text:?} {c:?}");
            }
        }
    }

    /// Accents aside, `e` finds `é` and `ê`, a word written with its accent apart (`e` and
    /// U+0301) too, and the places found are the text's own bytes; case stays as asked.
    #[test]
    fn accents_can_be_left_aside() {
        let plain = Compare { case_sensitive: false, ignore_accents: true };
        let text = "Été, fête et cafe\u{301}!";
        assert_eq!(occurrences(text, "ete", plain), vec![(0, 5), (8, 12)], "in Été and in fête");
        assert_eq!(occurrences(text, "fete", plain), vec![(7, 12)]);
        assert_eq!(occurrences(text, "café", plain), vec![(16, 20)], "the accent apart counts in the place");
        assert!(occurrences(text, "ete", Compare::case(false)).is_empty());
        let exact = Compare { case_sensitive: true, ignore_accents: true };
        assert_eq!(occurrences(text, "ete", exact), vec![(8, 12)], "case as written: É isn't e");
        assert_eq!(occurrences(text, "Ete", exact), vec![(0, 5)]);
        let (tags, props) = (Vec::new(), BTreeMap::new());
        let q = Query::parse_with("fete", plain);
        assert!(q.matches(&note(text, &tags, &props)));
        assert_eq!(q.hits(text), vec![(7, 12)]);
        assert!(!Query::parse("fete", false).matches(&note(text, &tags, &props)));
        assert_eq!(q.explain()["ignoreAccents"], serde_json::json!(true));
    }

    #[test]
    fn queries_combine_words_phrases_operators_and_exclusions() {
        let q = Query::parse(r#"plan "next week" -draft path:work tag:#project"#, false);
        let tags = vec!["project/alpha".to_string()];
        let props = BTreeMap::new();
        let c = note("The PLAN for next week.", &tags, &props);
        assert!(q.matches(&c));
        assert!(!q.matches(&note("plan for next week, draft", &tags, &props)));
        assert_eq!(Query::parse("plan", false).hits("A plan, a Plan"), vec![(2, 6), (10, 14)]);
        assert!(!Query::parse("-x", false).matches(&c), "only exclusions match nothing");
        assert!(Query::parse("", false).is_empty());
        let _ = Query::parse(r#"" "tag: -  path:"#, true);
        let _ = Query::parse("İ", false).hits("İstanbul");
        assert!(!Query::parse("tag:proj", false).matches(&c), "a tag matches whole, or as a parent");
    }

    #[test]
    fn or_groups_and_negated_groups() {
        let props = BTreeMap::new();
        let c = note("apples and pears", &[], &props);
        assert!(Query::parse("plums OR pears", false).matches(&c));
        assert!(!Query::parse("plums OR cherries", false).matches(&c));
        assert!(Query::parse("apples (plums OR pears)", false).matches(&c));
        assert!(!Query::parse("apples -(plums OR pears)", false).matches(&c));
        assert!(Query::parse("apples -(plums cherries)", false).matches(&c));
        assert!(Query::parse("file:plan OR nothing", false).matches(&c));
        assert!(Query::parse("path:(work plan)", false).matches(&c));
    }

    #[test]
    fn regular_expressions_match_and_highlight() {
        let props = BTreeMap::new();
        let c = note("Meeting on 2026-10-22 at noon", &[], &props);
        let q = Query::parse(r"/\d{4}-\d{2}-\d{2}/", false);
        assert!(q.error.is_none(), "{:?}", q.error);
        assert!(q.matches(&c));
        assert_eq!(q.hits("on 2026-10-22."), vec![(3, 13)]);
        assert!(Query::parse("/MEETING/", false).matches(&c), "case ignored");
        assert!(!Query::parse("match-case:/MEETING/", false).matches(&c));
        assert!(Query::parse(r"/a\/b/", false).matches(&note("x a/b y", &[], &props)), "escaped slash");
        let bad = Query::parse("/(unclosed/", false);
        assert!(bad.error.is_some() && bad.is_empty());
        assert!(Query::parse("file:/^Pl/", false).matches(&c));
    }

    #[test]
    fn line_block_section_and_task_scopes() {
        let props = BTreeMap::new();
        let text = "# Fruit\napples here\n\npears there\n# Veg\nleeks\n- [ ] buy leeks\n- [x] buy apples\n";
        let c = note(text, &[], &props);
        assert!(Query::parse("apples pears", false).matches(&c));
        assert!(!Query::parse("line:(apples pears)", false).matches(&c));
        assert!(Query::parse("line:(apples here)", false).matches(&c));
        assert!(!Query::parse("block:(fruit pears)", false).matches(&c));
        assert!(Query::parse("block:(pears leeks)", false).matches(&c));
        assert!(Query::parse("section:(apples pears)", false).matches(&c));
        assert!(!Query::parse("section:(apples leeks fruit)", false).matches(&c), "leeks are under Veg… and apples");
        assert!(Query::parse("task:leeks", false).matches(&c));
        assert!(Query::parse("task-todo:leeks", false).matches(&c));
        assert!(!Query::parse("task-done:leeks", false).matches(&c));
        assert!(Query::parse("task-done:apples", false).matches(&c));
        assert!(!Query::parse("task:pears", false).matches(&c));
        assert_eq!(Query::parse("line:(apples)", false).hits("apples here"), vec![(0, 6)]);
    }

    #[test]
    fn properties_and_case_operators() {
        let mut props = BTreeMap::new();
        props.insert("Status".to_string(), "In progress".into());
        let c = note("Text", &[], &props);
        assert!(Query::parse("[status]", false).matches(&c));
        assert!(Query::parse("[status:progress]", false).matches(&c));
        assert!(Query::parse("[status:done OR progress]", false).matches(&c));
        assert!(!Query::parse("[status:done]", false).matches(&c));
        assert!(!Query::parse("[author]", false).matches(&c));
        assert!(Query::parse("-[author] text", false).matches(&c));
        assert!(!Query::parse("match-case:text", false).matches(&c));
        assert!(Query::parse("ignore-case:TEXT", true).matches(&c));
        assert!(!Query::parse("TEXT", true).matches(&c));
    }

    #[test]
    fn hostile_queries_stay_bounded() {
        let props = BTreeMap::new();
        let c = note("x", &[], &props);
        let deep = format!("{}x{}", "(".repeat(10_000), ")".repeat(10_000));
        let q = Query::parse(&deep, false);
        let _ = q.matches(&c);
        let ops = "line:".repeat(5_000) + "x";
        let _ = Query::parse(&ops, false).matches(&c);
        let many = "a ".repeat(10_000);
        let _ = Query::parse(&many, false).matches(&c);
        let big = format!("/{}/", "a".repeat(10_000));
        assert!(Query::parse(&big, false).error.is_some());
        let huge = r"/(\w{1000}){1000}/";
        assert!(Query::parse(huge, false).error.is_some(), "the regex size limit holds");
        for junk in ["[", "[:]", "[]", "/", "//", "-", "--", "OR", "OR OR", ")(", "\"", "-(", "tag:#", "[a:", "é/ü/"]
        {
            let q = Query::parse(junk, false);
            let _ = q.matches(&c);
            let _ = q.hits("é ü x");
        }
    }
}
