//! The CSS subset: rules, selectors and declarations, read from untrusted text. Whatever is
//! outside the subset is skipped with a [`Diagnostic`], never an error: a theme with one bad
//! rule still applies the others, as in a browser.

use std::fmt;

/// Inputs above this size are refused (a theme is a few kilobytes).
pub const MAX_CSS_BYTES: usize = 1024 * 1024;
/// Caps on what one stylesheet may hold.
pub const MAX_RULES: usize = 10_000;
pub const MAX_DIAGNOSTICS: usize = 200;
const MAX_COMPOUNDS: usize = 32;

/// Something in the stylesheet that was skipped, and why. `line` is 1-based.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Diagnostic {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/// The colour scheme a rule is limited to (`@media (prefers-color-scheme: dark)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

/// How a compound selector relates to the one on its left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combinator {
    /// `a b`: an ancestor.
    Descendant,
    /// `a > b`: the parent.
    Child,
}

/// The node states a selector can ask for (`:hover`…), as bits of [`crate::State`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compound {
    /// `None` for `*` or no tag.
    pub tag: Option<String>,
    pub classes: Vec<String>,
    pub states: u8,
    pub root: bool,
}

/// A complex selector, stored right to left: `parts[0]` is the subject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selector {
    pub parts: Vec<(Compound, Combinator)>,
    /// (classes + pseudo-classes, tags), compared lexicographically.
    pub specificity: (u16, u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub name: String,
    pub value: String,
    pub important: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub selectors: Vec<Selector>,
    pub declarations: Vec<Declaration>,
    pub scheme: Option<Scheme>,
}

/// A parsed stylesheet and what was skipped in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stylesheet {
    pub rules: Vec<Rule>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Comments become spaces (newlines kept, so line numbers stay right).
fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                out.push(c);
                if c == '\\' {
                    if let Some(n) = chars.next() {
                        out.push(n);
                    }
                } else if c == q || c == '\n' {
                    quote = None;
                }
            }
            None if c == '/' && chars.peek() == Some(&'*') => {
                let _ = chars.next();
                out.push_str("  ");
                let mut prev = '\0';
                for c in chars.by_ref() {
                    out.push(if c == '\n' { '\n' } else { ' ' });
                    if prev == '*' && c == '/' {
                        break;
                    }
                    prev = c;
                }
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    sheet: Stylesheet,
}

impl<'a> Parser<'a> {
    fn line_at(&self, pos: usize) -> usize {
        self.src.get(..pos).map_or(1, |s| s.bytes().filter(|b| *b == b'\n').count().saturating_add(1))
    }

    fn diag(&mut self, pos: usize, message: impl Into<String>) {
        if self.sheet.diagnostics.len() < MAX_DIAGNOSTICS {
            let line = self.line_at(pos);
            self.sheet.diagnostics.push(Diagnostic { line, message: message.into() });
        }
    }

    fn rest(&self) -> &'a str {
        self.src.get(self.pos..).unwrap_or("")
    }

    fn skip_ws(&mut self) {
        let rest = self.rest();
        self.pos = self.pos.saturating_add(rest.len().saturating_sub(rest.trim_start().len()));
    }

    /// Byte offset (from `self.pos`) of the first `stop` character outside strings and
    /// parentheses, or `None`.
    fn find_outside(&self, stops: &[char]) -> Option<usize> {
        let mut depth = 0usize;
        let mut quote: Option<char> = None;
        let mut escaped = false;
        for (i, c) in self.rest().char_indices() {
            if let Some(q) = quote {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
                continue;
            }
            match c {
                '"' | '\'' => quote = Some(c),
                '(' => depth = depth.saturating_add(1),
                ')' => depth = depth.saturating_sub(1),
                _ if depth == 0 && stops.contains(&c) => return Some(i),
                _ => {}
            }
        }
        None
    }

    /// The block after `{` at `self.pos`: returns its inner text and moves past its `}`.
    fn block(&mut self) -> Option<(usize, &'a str)> {
        let start = self.pos.saturating_add(1);
        let mut depth = 0usize;
        let mut quote: Option<char> = None;
        for (i, c) in self.rest().char_indices() {
            if let Some(q) = quote {
                if c == q {
                    quote = None;
                }
                continue;
            }
            match c {
                '"' | '\'' => quote = Some(c),
                '{' => depth = depth.saturating_add(1),
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        let end = self.pos.saturating_add(i);
                        let inner = self.src.get(start..end).unwrap_or("");
                        self.pos = end.saturating_add(1);
                        return Some((start, inner));
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn rules(&mut self, scheme: Option<Scheme>) {
        loop {
            self.skip_ws();
            if self.rest().is_empty() {
                return;
            }
            if self.sheet.rules.len() >= MAX_RULES {
                let pos = self.pos;
                self.diag(pos, format!("more than {MAX_RULES} rules: the rest is ignored"));
                return;
            }
            let at = self.pos;
            if self.rest().starts_with('@') {
                self.at_rule(at, scheme);
                continue;
            }
            let Some(brace) = self.find_outside(&['{', '}']) else {
                self.diag(at, "a selector without a `{ … }` block: ignored");
                return;
            };
            let prelude = self.rest().get(..brace).unwrap_or("").trim().to_string();
            self.pos = self.pos.saturating_add(brace);
            if self.rest().starts_with('}') {
                self.diag(at, "an unexpected `}`: ignored");
                self.pos = self.pos.saturating_add(1);
                continue;
            }
            let Some((body_at, body)) = self.block() else {
                self.diag(at, "a block is not closed: the rest of the stylesheet is ignored");
                self.pos = self.src.len();
                return;
            };
            if body.contains('{') {
                self.diag(body_at, "nested blocks are not supported: rule ignored");
                continue;
            }
            let selectors = self.selectors(at, &prelude);
            let declarations = self.declarations(body_at, body);
            if !selectors.is_empty() && !declarations.is_empty() {
                self.sheet.rules.push(Rule { selectors, declarations, scheme });
            }
        }
    }

    fn at_rule(&mut self, at: usize, scheme: Option<Scheme>) {
        let Some(end) = self.find_outside(&['{', ';']) else {
            self.diag(at, "an unfinished at-rule: the rest of the stylesheet is ignored");
            self.pos = self.src.len();
            return;
        };
        let prelude = self.rest().get(..end).unwrap_or("").trim().to_string();
        self.pos = self.pos.saturating_add(end);
        if self.rest().starts_with(';') {
            self.pos = self.pos.saturating_add(1);
            self.diag(at, format!("`{}` is not supported: ignored", prelude.split_whitespace().next().unwrap_or("@")));
            return;
        }
        let Some((body_at, body)) = self.block() else {
            self.diag(at, "a block is not closed: the rest of the stylesheet is ignored");
            self.pos = self.src.len();
            return;
        };
        let compact: String = prelude.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
        let wanted = match compact.as_str() {
            "@media(prefers-color-scheme:dark)" => Some(Scheme::Dark),
            "@media(prefers-color-scheme:light)" => Some(Scheme::Light),
            _ => None,
        };
        match wanted {
            Some(w) if scheme.is_none() || scheme == Some(w) => {
                let mut inner = Parser { src: body, pos: 0, sheet: Stylesheet::default() };
                inner.rules(Some(w));
                let offset = self.line_at(body_at).saturating_sub(1);
                for mut d in inner.sheet.diagnostics {
                    d.line = d.line.saturating_add(offset);
                    if self.sheet.diagnostics.len() < MAX_DIAGNOSTICS {
                        self.sheet.diagnostics.push(d);
                    }
                }
                let room = MAX_RULES.saturating_sub(self.sheet.rules.len());
                self.sheet.rules.extend(inner.sheet.rules.into_iter().take(room));
            }
            _ => self
                .diag(at, format!("`{prelude}` is not supported (only `@media (prefers-color-scheme: …)`): ignored")),
        }
    }

    fn selectors(&mut self, at: usize, prelude: &str) -> Vec<Selector> {
        let mut out = Vec::new();
        for part in prelude.split(',') {
            match parse_selector(part.trim()) {
                Ok(s) => out.push(s),
                Err(why) => self.diag(at, format!("selector `{}`: {why}; ignored", part.trim())),
            }
        }
        out
    }

    fn declarations(&mut self, at: usize, body: &str) -> Vec<Declaration> {
        let mut out = Vec::new();
        let mut p = Parser { src: body, pos: 0, sheet: Stylesheet::default() };
        loop {
            p.skip_ws();
            if p.rest().is_empty() {
                break;
            }
            let end = p.find_outside(&[';']).unwrap_or(p.rest().len());
            let decl = p.rest().get(..end).unwrap_or("").trim();
            let decl_at = at.saturating_add(p.pos);
            p.pos = p.pos.saturating_add(end).saturating_add(1);
            if decl.is_empty() {
                continue;
            }
            let Some((name, value)) = decl.split_once(':') else {
                self.diag(decl_at, format!("`{decl}` is not a declaration (`name: value`): ignored"));
                continue;
            };
            let name = name.trim();
            let custom = name.starts_with("--");
            let name = if custom { name.to_string() } else { name.to_ascii_lowercase() };
            let mut value = value.trim();
            let mut important = false;
            if let Some(v) = strip_important(value) {
                value = v;
                important = true;
            }
            if name.is_empty() || (!custom && value.is_empty()) {
                self.diag(decl_at, format!("`{decl}` has no name or no value: ignored"));
                continue;
            }
            if !custom && !crate::value::is_known_property(&name) {
                self.diag(decl_at, format!("property `{name}` is not supported: ignored"));
                continue;
            }
            out.push(Declaration { name, value: value.to_string(), important });
        }
        out
    }
}

fn strip_important(value: &str) -> Option<&str> {
    let lower = value.to_ascii_lowercase();
    let at = lower.rfind('!')?;
    let flag: String = lower.get(at.saturating_add(1)..)?.chars().filter(|c| !c.is_whitespace()).collect();
    (flag == "important").then(|| value.get(..at).unwrap_or("").trim_end())
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '-' || c == '_'
}

/// One complex selector: compounds joined by spaces or `>`.
pub fn parse_selector(text: &str) -> Result<Selector, String> {
    if text.is_empty() {
        return Err("empty".into());
    }
    let mut compounds: Vec<(Compound, Combinator)> = Vec::new();
    let mut pending = Combinator::Descendant;
    let mut chars = text.chars().peekable();
    let mut current: Option<Compound> = None;
    let finish =
        |cur: &mut Option<Compound>, list: &mut Vec<(Compound, Combinator)>, comb: Combinator| -> Result<(), String> {
            if let Some(c) = cur.take() {
                if list.len() >= MAX_COMPOUNDS {
                    return Err("too long".into());
                }
                list.push((c, comb));
            }
            Ok(())
        };
    let mut comb_for_current = Combinator::Descendant;
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || c == '>' {
            let mut saw_child = false;
            while let Some(&w) = chars.peek() {
                if w == '>' {
                    if saw_child {
                        return Err("`> >`".into());
                    }
                    saw_child = true;
                } else if !w.is_whitespace() {
                    break;
                }
                let _ = chars.next();
            }
            finish(&mut current, &mut compounds, comb_for_current)?;
            if compounds.is_empty() && saw_child {
                return Err("starts with `>`".into());
            }
            pending = if saw_child { Combinator::Child } else { Combinator::Descendant };
            continue;
        }
        if current.is_none() {
            current = Some(Compound::default());
            comb_for_current = pending;
        }
        let Some(cur) = current.as_mut() else { break };
        match c {
            '*' => {
                let _ = chars.next();
            }
            '.' | ':' | '#' => {
                let _ = chars.next();
                if c == ':' && chars.peek() == Some(&':') {
                    return Err("pseudo-elements (`::`) are not supported".into());
                }
                let mut name = String::new();
                while let Some(&n) = chars.peek().filter(|n| is_ident_char(**n)) {
                    name.push(n);
                    let _ = chars.next();
                }
                if name.is_empty() {
                    return Err(format!("`{c}` without a name"));
                }
                match c {
                    '.' => cur.classes.push(name),
                    '#' => return Err("ids (`#`) are not supported; use a class".into()),
                    _ => match name.to_ascii_lowercase().as_str() {
                        "root" => cur.root = true,
                        other => match crate::State::from_pseudo(other) {
                            Some(bit) => cur.states |= bit,
                            None => return Err(format!("`:{other}` is not supported")),
                        },
                    },
                }
            }
            c if is_ident_char(c) => {
                let mut name = String::new();
                while let Some(&n) = chars.peek().filter(|n| is_ident_char(**n)) {
                    name.push(n.to_ascii_lowercase());
                    let _ = chars.next();
                }
                if cur.tag.is_some() || !cur.classes.is_empty() || cur.states != 0 || cur.root {
                    return Err(format!("the tag `{name}` must come first in its part"));
                }
                cur.tag = Some(name);
            }
            '[' => return Err("attribute selectors are not supported".into()),
            '+' | '~' => return Err(format!("the `{c}` combinator is not supported")),
            other => return Err(format!("unexpected `{other}`")),
        }
    }
    if current.is_none() && pending == Combinator::Child {
        return Err("ends with `>`".into());
    }
    finish(&mut current, &mut compounds, comb_for_current)?;
    if compounds.is_empty() {
        return Err("empty".into());
    }
    let mut classes = 0u16;
    let mut tags = 0u16;
    for (c, _) in &compounds {
        let n = c.classes.len().saturating_add(c.states.count_ones() as usize).saturating_add(usize::from(c.root));
        classes = classes.saturating_add(u16::try_from(n).unwrap_or(u16::MAX));
        tags = tags.saturating_add(u16::from(c.tag.is_some()));
    }
    // Stored right to left; each part keeps the combinator that links it to the part on its
    // left (the next one in `parts`).
    let parts: Vec<(Compound, Combinator)> = compounds.into_iter().rev().collect();
    Ok(Selector { parts, specificity: (classes, tags) })
}

/// Parse a stylesheet. Never fails: what can't be used is skipped and reported.
pub fn parse(css: &str) -> Stylesheet {
    if css.len() > MAX_CSS_BYTES {
        return Stylesheet {
            rules: Vec::new(),
            diagnostics: vec![Diagnostic { line: 1, message: format!("larger than {MAX_CSS_BYTES} bytes: ignored") }],
        };
    }
    let clean = strip_comments(css);
    let mut p = Parser { src: &clean, pos: 0, sheet: Stylesheet::default() };
    p.rules(None);
    p.sheet
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_selectors_and_declarations() {
        let s = parse("/* c */ :root { --a: 1px; color: red !important }\nh1, .x > em.y:hover { font-size: 2em; }");
        assert!(s.diagnostics.is_empty(), "{:?}", s.diagnostics);
        assert_eq!(s.rules.len(), 2);
        let r = &s.rules[1];
        assert_eq!(r.selectors.len(), 2);
        assert_eq!(r.selectors[1].specificity, (3, 1));
        // Right to left: `em.y:hover` is the subject, its parent is `.x`.
        let (subject, comb) = &r.selectors[1].parts[0];
        assert_eq!(subject.tag.as_deref(), Some("em"));
        assert_eq!(*comb, Combinator::Child);
        assert!(s.rules[0].declarations[1].important);
        assert_eq!(s.rules[0].declarations[0].name, "--a");
    }

    #[test]
    fn unsupported_things_are_reported_and_skipped() {
        let s = parse(
            "a[href] { color: red }\n@import url(x.css);\n#id { color: red }\nh1 { colour: red; color: blue }\n@font-face { src: x }",
        );
        assert_eq!(s.rules.len(), 1);
        let lines: Vec<usize> = s.diagnostics.iter().map(|d| d.line).collect();
        assert_eq!(lines, vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn media_color_scheme_scopes_rules() {
        let s = parse("@media (prefers-color-scheme: dark) {\n  p { color: white }\n  q[x] {}\n}");
        assert_eq!(s.rules.len(), 1);
        assert_eq!(s.rules[0].scheme, Some(Scheme::Dark));
        assert_eq!(s.diagnostics.first().map(|d| d.line), Some(3));
    }

    #[test]
    fn hostile_css_never_panics() {
        for junk in [
            "{",
            "}",
            "a{",
            "a{b:",
            "@",
            "@media{",
            "/*",
            "\"",
            "a > > b{}",
            "> a{}",
            "a >{}",
            "::x{}",
            "a{b:c}}}",
            "é{é:é}",
        ] {
            let _ = parse(junk);
        }
    }
}
