//! The CSS subset: rules, selectors and declarations, read from untrusted text. Whatever is
//! outside the subset is skipped with a [`Diagnostic`], never an error: a theme with one bad
//! rule still applies the others, as in a browser.

use std::fmt;

/// Inputs above this size are refused (a theme is a few kilobytes).
pub const MAX_CSS_BYTES: usize = 1024 * 1024;
/// Caps on what one stylesheet may hold.
pub const MAX_RULES: usize = 10_000;
/// The most diagnostics kept for one stylesheet.
pub const MAX_DIAGNOSTICS: usize = 200;
const MAX_COMPOUNDS: usize = 32;

/// Something in the stylesheet that was skipped (an error) or that can't have an effect (a
/// warning), and why. `line` is 1-based.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Diagnostic {
    /// Where.
    pub line: usize,
    /// What, for the theme's author.
    pub message: String,
    /// How serious.
    pub level: Level,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
/// How serious a [`Diagnostic`] is.
pub enum Level {
    /// Outside the subset or invalid: skipped.
    Error,
    /// Kept, but it can never apply (see `vocab::lint`).
    Warning,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.level {
            Level::Error => "error",
            Level::Warning => "warning",
        };
        write!(f, "line {}: {level}: {}", self.line, self.message)
    }
}

/// The colour scheme a rule is limited to (`@media (prefers-color-scheme: dark)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// Dark text on a light ground.
    Light,
    /// Light text on a dark ground.
    Dark,
}

impl Scheme {
    /// Both schemes.
    pub const ALL: [Scheme; 2] = [Scheme::Light, Scheme::Dark];

    /// `light` or `dark`, as settings and commands write it.
    pub const fn name(self) -> &'static str {
        match self {
            Scheme::Light => "light",
            Scheme::Dark => "dark",
        }
    }

    /// The scheme called `name`.
    pub fn parse(name: &str) -> Option<Scheme> {
        Scheme::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The class the root node carries in this scheme (`theme-light`, `theme-dark`).
    pub const fn class(self) -> &'static str {
        match self {
            Scheme::Light => "theme-light",
            Scheme::Dark => "theme-dark",
        }
    }

    /// The opposite scheme.
    pub const fn other(self) -> Scheme {
        match self {
            Scheme::Light => Scheme::Dark,
            Scheme::Dark => Scheme::Light,
        }
    }
}

/// The schemes a stylesheet has something for ([`Stylesheet::variants`]): a theme may be made
/// for light, for dark, or for both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variants {
    /// It has something for the light scheme.
    pub light: bool,
    /// It has something for the dark scheme.
    pub dark: bool,
}

impl Variants {
    /// Made for both schemes.
    pub const BOTH: Variants = Variants { light: true, dark: true };

    /// Whether `scheme` is one of them.
    pub const fn has(self, scheme: Scheme) -> bool {
        match scheme {
            Scheme::Light => self.light,
            Scheme::Dark => self.dark,
        }
    }

    /// The one scheme it has, when it has only one.
    pub const fn only(self) -> Option<Scheme> {
        match (self.light, self.dark) {
            (true, false) => Some(Scheme::Light),
            (false, true) => Some(Scheme::Dark),
            _ => None,
        }
    }
}

/// How a compound selector relates to the one on its left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combinator {
    /// `a b`: an ancestor.
    Descendant,
    /// `a > b`: the parent.
    Child,
}

/// A compound selector: a tag (or a pseudo-element such as `::selection`, stored as its tag),
/// classes, the node states it asks for (`:hover`…, as bits of [`crate::State`]), `:root`, and
/// `:is()` / `:where()` / `:not()` filters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compound {
    /// `None` for `*` or no tag.
    pub tag: Option<String>,
    /// The classes it asks for, all of them.
    pub classes: Vec<String>,
    /// The states it asks for, as bits of [`crate::State`].
    pub states: u8,
    /// `:root`: only the path's first node.
    pub root: bool,
    /// Its `:is()`, `:where()` and `:not()`.
    pub filters: Vec<Filter>,
}

/// `:is(a, b)`, `:where(a, b)`, `:not(a, b)`: a list of compound selectors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// How the list counts.
    pub kind: FilterKind,
    /// The selectors of the list.
    pub list: Vec<Compound>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Which filter a [`Filter`] is.
pub enum FilterKind {
    /// Matches when one of the list matches; specificity of the most specific.
    Is,
    /// Like `Is`, without specificity.
    Where,
    /// Matches when none of the list matches; specificity of the most specific.
    Not,
}

/// The pseudo-elements of the subset: each is a node of its own in the style tree, under the
/// element it belongs to (`h1::selection` is the selected text of an `h1`).
pub const PSEUDO_ELEMENTS: &[&str] = &["selection"];

/// How deeply `:is()` / `:where()` / `:not()` may nest.
const MAX_FILTER_DEPTH: usize = 4;

impl Compound {
    /// Whether anything was read into it (`*` adds nothing).
    fn has_anything(&self) -> bool {
        self.tag.is_some() || !self.classes.is_empty() || self.states != 0 || self.root || !self.filters.is_empty()
    }

    /// (classes + pseudo-classes, tags + pseudo-elements).
    pub fn specificity(&self) -> (u16, u16) {
        let n =
            self.classes.len().saturating_add(self.states.count_ones() as usize).saturating_add(usize::from(self.root));
        let mut spec = (u16::try_from(n).unwrap_or(u16::MAX), u16::from(self.tag.is_some()));
        for f in &self.filters {
            if f.kind == FilterKind::Where {
                continue;
            }
            let best = f.list.iter().map(Compound::specificity).max().unwrap_or((0, 0));
            spec = (spec.0.saturating_add(best.0), spec.1.saturating_add(best.1));
        }
        spec
    }
}

/// A complex selector, stored right to left: `parts[0]` is the subject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selector {
    /// The subject first; each part keeps what links it to the next one, on its left.
    pub parts: Vec<(Compound, Combinator)>,
    /// (classes + pseudo-classes, tags), compared lexicographically.
    pub specificity: (u16, u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// `name: value`, in a rule.
pub struct Declaration {
    /// The property, in lower case unless it is a custom property.
    pub name: String,
    /// What it is set to, as written.
    pub value: String,
    /// It ended in `!important`.
    pub important: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// `selectors { declarations }`.
pub struct Rule {
    /// Where the rule starts (1-based), for diagnostics about it.
    pub line: usize,
    /// What it applies to: any one of them.
    pub selectors: Vec<Selector>,
    /// What it sets.
    pub declarations: Vec<Declaration>,
    /// The scheme it is limited to.
    pub scheme: Option<Scheme>,
}

/// A parsed stylesheet and what was skipped in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stylesheet {
    /// The rules, in the order of the source: the cascade depends on it.
    pub rules: Vec<Rule>,
    /// What was skipped, and why.
    pub diagnostics: Vec<Diagnostic>,
}

impl Stylesheet {
    /// The schemes the sheet styles. A rule is for one scheme when it is in
    /// `@media (prefers-color-scheme: …)` or when each of its selectors asks for the scheme's
    /// class (`.theme-dark …`); any other rule is for both. A sheet with no rules is for both
    /// (it changes nothing in either).
    pub fn variants(&self) -> Variants {
        let mut v = Variants { light: false, dark: false };
        for rule in &self.rules {
            match rule.scheme.or_else(|| rule.selectors_scheme()) {
                Some(Scheme::Light) => v.light = true,
                Some(Scheme::Dark) => v.dark = true,
                None => return Variants::BOTH,
            }
        }
        if v.light || v.dark { v } else { Variants::BOTH }
    }
}

impl Rule {
    /// The scheme every selector of the rule asks for with its class, if they agree.
    fn selectors_scheme(&self) -> Option<Scheme> {
        let mut found = None;
        for sel in &self.selectors {
            let s = sel.scheme()?;
            if found.is_some_and(|f| f != s) {
                return None;
            }
            found = Some(s);
        }
        found
    }
}

impl Selector {
    /// The scheme the selector asks for: one of its compounds has the scheme's class.
    fn scheme(&self) -> Option<Scheme> {
        Scheme::ALL.into_iter().find(|s| self.parts.iter().any(|(c, _)| c.classes.iter().any(|k| k == s.class())))
    }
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
            self.sheet.diagnostics.push(Diagnostic { line, message: message.into(), level: Level::Error });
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
                let line = self.line_at(at);
                self.sheet.rules.push(Rule { line, selectors, declarations, scheme });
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
                self.sheet.rules.extend(inner.sheet.rules.into_iter().take(room).map(|mut r| {
                    r.line = r.line.saturating_add(offset);
                    r
                }));
            }
            _ => self
                .diag(at, format!("`{prelude}` is not supported (only `@media (prefers-color-scheme: …)`): ignored")),
        }
    }

    fn selectors(&mut self, at: usize, prelude: &str) -> Vec<Selector> {
        let mut out = Vec::new();
        for part in crate::value::split_top(prelude, ',') {
            match parse_selector(part) {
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
            if !custom && !crate::props::is_known(&name) {
                self.diag(decl_at, format!("property `{name}` is not supported: ignored"));
                continue;
            }
            // Values with `var()` can only be checked once substituted, by the cascade.
            if !custom
                && !value.contains("var(")
                && let Err(why) = crate::props::validate(&name, value)
            {
                self.diag(decl_at, format!("{why}: ignored"));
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
    selector_at_depth(text, 0)
}

/// The text inside the parentheses that start at `chars` (just past `(`), up to the matching
/// `)`, which is consumed.
fn parenthesized(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Result<String, String> {
    let mut depth = 1usize;
    let mut inner = String::new();
    for c in chars.by_ref() {
        match c {
            '(' => depth = depth.saturating_add(1),
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok(inner);
                }
            }
            _ => {}
        }
        inner.push(c);
    }
    Err("a `(` is not closed".into())
}

/// The argument of `:is()` / `:where()` / `:not()`: compound selectors, comma separated.
fn compound_list(inner: &str, depth: usize) -> Result<Vec<Compound>, String> {
    let mut out = Vec::new();
    for part in crate::value::split_top(inner, ',') {
        let sel = selector_at_depth(part, depth)?;
        match sel.parts.as_slice() {
            [(c, _)] if c.tag.as_deref().is_none_or(|t| !t.starts_with("::")) => out.push(c.clone()),
            _ => return Err(
                "only compound selectors (no combinators, no pseudo-elements) go in `:is()`, `:where()` and `:not()`"
                    .into(),
            ),
        }
    }
    Ok(out)
}

/// One selector being read, left to right.
struct Reading<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    /// How deep in `:is()`, `:where()` and `:not()` this selector is.
    depth: usize,
    /// The parts finished, each with what links it to the part on its left.
    parts: Vec<(Compound, Combinator)>,
    /// The part being read, and what links it to the part on its left.
    current: Option<Compound>,
    link: Combinator,
    /// The combinator read last: it links the next part.
    pending: Combinator,
    /// A pseudo-element ends the selector.
    ended: bool,
}

impl Reading<'_> {
    /// The part being read, started if none is.
    fn part(&mut self) -> &mut Compound {
        let (pending, link) = (self.pending, &mut self.link);
        self.current.get_or_insert_with(|| {
            *link = pending;
            Compound::default()
        })
    }

    /// The part being read is complete.
    fn finish(&mut self) -> Result<(), String> {
        if let Some(c) = self.current.take() {
            if self.parts.len() >= MAX_COMPOUNDS {
                return Err("too long".into());
            }
            self.parts.push((c, self.link));
        }
        Ok(())
    }

    fn skip(&mut self) {
        let _ = self.chars.next();
    }

    /// The name that starts here.
    fn name(&mut self) -> String {
        let mut name = String::new();
        while let Some(&n) = self.chars.peek().filter(|n| is_ident_char(**n)) {
            name.push(n);
            self.skip();
        }
        name
    }

    /// Spaces and `>` between two parts.
    fn combinator(&mut self) -> Result<(), String> {
        let mut saw_child = false;
        while let Some(&w) = self.chars.peek() {
            if w == '>' {
                if saw_child {
                    return Err("`> >`".into());
                }
                saw_child = true;
            } else if !w.is_whitespace() {
                break;
            }
            self.skip();
        }
        self.finish()?;
        if self.parts.is_empty() && saw_child {
            return Err("starts with `>`".into());
        }
        self.pending = if saw_child { Combinator::Child } else { Combinator::Descendant };
        Ok(())
    }

    /// A tag: only the start of a part may have one.
    fn tag(&mut self) -> Result<(), String> {
        let name = self.name().to_ascii_lowercase();
        let part = self.part();
        if part.has_anything() {
            return Err(format!("the tag `{name}` must come first in its part"));
        }
        part.tag = Some(name);
        Ok(())
    }

    /// What follows `.`, `:`, `::` or `#` (`mark`, the next character).
    fn marked(&mut self, mark: char) -> Result<(), String> {
        self.skip();
        let pseudo_element = mark == ':' && self.chars.peek() == Some(&':');
        if pseudo_element {
            self.skip();
        }
        let name = self.name();
        if name.is_empty() {
            return Err(format!("`{mark}` without a name"));
        }
        let lower = name.to_ascii_lowercase();
        match mark {
            _ if pseudo_element => self.pseudo_element(&name, &lower),
            '.' => {
                self.part().classes.push(name);
                Ok(())
            }
            '#' => Err("ids (`#`) are not supported; use a class".into()),
            _ => self.pseudo_class(&lower),
        }
    }

    /// `::name`. `h1::selection` is a `::selection` node whose parent is the `h1`.
    fn pseudo_element(&mut self, name: &str, lower: &str) -> Result<(), String> {
        if !PSEUDO_ELEMENTS.contains(&lower) {
            return Err(format!("the pseudo-element `::{name}` is not supported (only `::selection`)"));
        }
        if self.part().has_anything() {
            self.finish()?;
            self.link = Combinator::Child;
        }
        self.current = Some(Compound { tag: Some(format!("::{lower}")), ..Compound::default() });
        self.ended = true;
        Ok(())
    }

    /// `:name`: `:root`, a filter on a list of selectors, or a state.
    fn pseudo_class(&mut self, lower: &str) -> Result<(), String> {
        let kind = match lower {
            "root" => {
                self.part().root = true;
                return Ok(());
            }
            "is" => FilterKind::Is,
            "where" => FilterKind::Where,
            "not" => FilterKind::Not,
            other => {
                let Some(bit) = crate::State::from_pseudo(other) else {
                    return Err(format!("`:{other}` is not supported"));
                };
                self.part().states |= bit;
                return Ok(());
            }
        };
        if self.chars.next() != Some('(') {
            return Err(format!("`:{lower}` needs its selectors in parentheses"));
        }
        let inner = parenthesized(&mut self.chars)?;
        let list = compound_list(&inner, self.depth.saturating_add(1))?;
        self.part().filters.push(Filter { kind, list });
        Ok(())
    }

    /// The selector read. Its parts are stored right to left; each keeps the combinator that
    /// links it to the part on its left (the next one in `parts`).
    fn selector(mut self) -> Result<Selector, String> {
        if self.current.is_none() && self.pending == Combinator::Child {
            return Err("ends with `>`".into());
        }
        self.finish()?;
        if self.parts.is_empty() {
            return Err("empty".into());
        }
        let mut specificity = (0u16, 0u16);
        for (c, _) in &self.parts {
            let (a, b) = c.specificity();
            specificity = (specificity.0.saturating_add(a), specificity.1.saturating_add(b));
        }
        Ok(Selector { parts: self.parts.into_iter().rev().collect(), specificity })
    }
}

fn selector_at_depth(text: &str, depth: usize) -> Result<Selector, String> {
    if text.is_empty() {
        return Err("empty".into());
    }
    if depth > MAX_FILTER_DEPTH {
        return Err("`:is()`, `:where()` and `:not()` nest too deeply".into());
    }
    let mut r = Reading {
        chars: text.chars().peekable(),
        depth,
        parts: Vec::new(),
        current: None,
        link: Combinator::Descendant,
        pending: Combinator::Descendant,
        ended: false,
    };
    while let Some(&c) = r.chars.peek() {
        if r.ended {
            return Err("nothing may follow a pseudo-element".into());
        }
        match c {
            c if c.is_whitespace() || c == '>' => r.combinator()?,
            '*' => {
                let _ = r.part();
                r.skip();
            }
            '.' | ':' | '#' => {
                let _ = r.part();
                r.marked(c)?;
            }
            c if is_ident_char(c) => r.tag()?,
            '[' => return Err("attribute selectors are not supported".into()),
            '+' | '~' => return Err(format!("the `{c}` combinator is not supported")),
            other => return Err(format!("unexpected `{other}`")),
        }
    }
    r.selector()
}

/// Parse a stylesheet. Never fails: what can't be used is skipped and reported.
pub fn parse(css: &str) -> Stylesheet {
    if css.len() > MAX_CSS_BYTES {
        return Stylesheet {
            rules: Vec::new(),
            diagnostics: vec![Diagnostic {
                line: 1,
                message: format!("larger than {MAX_CSS_BYTES} bytes: ignored"),
                level: Level::Error,
            }],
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
    fn functional_pseudo_classes_and_pseudo_elements() {
        let s = parse(
            "li:not(.done, .task) { color: red }\n:where(h1, h2) em { color: red }\n:is(h1, h2.x) { color: red }\n\
             h1::selection { color: red }\n::selection { color: red }",
        );
        assert!(s.diagnostics.is_empty(), "{:?}", s.diagnostics);
        let spec: Vec<(u16, u16)> = s.rules.iter().map(|r| r.selectors[0].specificity).collect();
        assert_eq!(spec, vec![(1, 1), (0, 1), (1, 1), (0, 2), (0, 1)]);
        // `h1::selection` is a `::selection` node whose parent is an `h1`.
        let parts = &s.rules[3].selectors[0].parts;
        assert_eq!(parts[0].0.tag.as_deref(), Some("::selection"));
        assert_eq!(parts[0].1, Combinator::Child);
        assert_eq!(parts[1].0.tag.as_deref(), Some("h1"));
        let bad = parse("li:not(a > b) { color: red }\n::before { color: red }\np::selection:hover { color: red }");
        assert_eq!(bad.rules.len(), 0);
        assert_eq!(bad.diagnostics.len(), 3);
    }

    #[test]
    fn invalid_values_are_reported_with_their_line() {
        let s = parse("h1 {\n  color: nope;\n  padding: 1px;\n  margin: var(--x);\n}");
        assert_eq!(s.diagnostics.iter().map(|d| d.line).collect::<Vec<_>>(), vec![2]);
        assert_eq!(s.rules[0].declarations.len(), 2);
        assert_eq!(s.rules[0].line, 1);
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
            ":is({}",
            ":not(a b){}",
            ":is(:is(:is(:is(:is(:is(a)))))){}",
            "a::selection b{}",
            "a{b:c}}}",
            "é{é:é}",
        ] {
            let _ = parse(junk);
        }
    }
}
